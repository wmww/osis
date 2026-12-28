//! Whom the node dials and when (spec/sync-opens.md §1 Where to dial, Whom to dial, Redial, Dial
//! timeout, One connection per pair).
//!
//! A **candidate** is a transport key with a node name to look for there (spec/sync-opens.md §2 Node name), and the
//! reasons it is one (`Why`), each with the address it gives: the dial peers of a unit this node syncs
//! (`Engine::dial_peers`), redeem's hints (`Redemptions::dial_hints`) and configured addresses. A discovered node, and a
//! configured address given alone, have no name: they serve the names known with their key, and where there are none are a candidate of their
//! own, at which every name known is looked for. Reasons are priorities, never a filter on what opens: they order the
//! dials, nothing else.
//!
//! A candidate known at several addresses dials the one of its best reason, and after a failed
//! dial the next of its others at once, in turn; once each has failed in a turn the retry rule
//! applies (spec/sync-opens.md §1 Redial): at most one dial per distinct address per `REDIAL_MS`.
//!
//! One retry rule: a candidate not connected is due again `REDIAL_MS` after its last dial; one
//! whose connection closed sharing nothing (keep or close) is **quiet**: due only after a change
//! this node knows of that could make a peer share something (`Opens::changed_end` moved, or a link or locator
//! followed anew: `Redemptions::follows`), and
//! still no sooner than `REDIAL_MS` after its last dial, so a stream of changes dials each peer at
//! most once per `REDIAL_MS`. A link or locator followed anew dials at once every hinted and
//! every quiet candidate (`changed`), one dialed or connected already once that ends: a redemption is
//! its user's, and waits on whoever may answer it. A new address dials at once. Dials go out while fewer than
//! `max_peers` connections it dialed share something or are
//! being dialed, by priority, then the longest undialed first (no candidate starves the others of
//! slots). Connections others made take none of them.
//!
//! A name is **met** while this node has nobody more to show there (`Opens::lacks`, `cover`): no candidate of it is dialed
//! then. So a node is dialed once per actor of this node's that meets it, by whichever of its keys, and not where it
//! dialed this one.
//!
//! Work follows change: the due candidates wait in priority order, the waiting ones by time, the
//! quiet ones apart; a step with nothing due touches no candidate. A change moves the quiet
//! candidates only.

use crate::opens::Name;
use crate::types::{ConnId, FromEngine, OrFail, Unit};
use osis_base::memo::Effects;
use osis_base::Mono;
use osis_engine::Engine;
use osis_blob::{Address, DialHint};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;


/// `REDIAL_MS` (spec/sync-opens.md §1, local policy): a candidate not connected is dialed again
/// this long after its last dial (a quiet one only after a change, and no sooner). Minor
/// consequence: at 0 a failing peer is dialed at every event and a quiet one at every change; at
/// infinity a peer is dialed again only at a new address.
pub const REDIAL_MS: u64 = 30_000;

/// Discovered candidates remembered (spec/sync-transport.md §4: what a node remembers of its
/// discoveries is bounded): past it the oldest discovery is forgotten. Resource bound against a
/// LAN announcing fresh keys: at 0 discovery dials nothing; at infinity a flood of announcements
/// fills memory.
pub const DISCOVERED_KEEP: usize = 1024;

/// A candidate: a transport key and the name looked for there; none: every name known.
pub type Id = ([u8; 32], Option<Name>);

/// The places a hint gives.
pub fn places(h: &DialHint) -> impl Iterator<Item = (Option<Name>, Address)> + '_ {
    h.urls.iter().map(|u| (Some(h.name), Address { url: u.clone(), key: h.dialable }))
}

/// Why a key is a candidate, best first: its priority among due dials.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Why {
    /// A dial peer of a unit this node syncs (`Engine::dial_peers`).
    Sync(Unit),
    /// A dial hint of redeem (`Redemptions::dial_hints`): a granting or link-sharing node.
    Hint,
    /// A configured address (`SyncConfig::dial`).
    Configured,
    /// Found by discovery (`Input::Discovered`).
    Discovered,
}

impl Why {
    fn rank(&self) -> u8 {
        match self {
            Why::Sync(_) => 0,
            Why::Hint => 1,
            Why::Configured => 2,
            Why::Discovered => 3,
        }
    }
}

/// Where a candidate stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// No dial of its own under way.
    Idle,
    Dialing(ConnId),
    /// Up, with nobody shown there yet.
    Up(ConnId),
}

#[derive(Clone, Debug)]
struct Cand {
    /// Each reason with each address it gives: a dial list is written by many, so one entry hides no other.
    why: BTreeSet<(Why, Address)>,
    /// Its distinct addresses, each with the count of reasons giving it.
    addrs: BTreeMap<Address, usize>,
    state: State,
    /// Of one with no name: the name last found there.
    found: Option<Name>,
    /// Its last dial.
    last: Option<Mono>,
    /// Its connection closed sharing nothing: due only after a change.
    quiet: bool,
    /// Its dials that failed: its next dial goes to its address of that turn (`address`).
    failed: usize,
    /// Where it waits while idle: due now (its place), or at a time.
    wait: Option<Wait>,
}

/// A due candidate's place: priority, then the longest undialed (never dialed first).
type Place = (u8, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Due(Place),
    At(Mono),
}

impl Cand {
    fn rank(&self) -> u8 {
        self.why.first().map_or(u8::MAX, |x| x.0.rank())
    }

    fn place(&self) -> Place {
        (self.rank(), self.last.map_or(0, |t| t.0.saturating_add(1)))
    }

    /// `why` gives `to`; whether it did not before.
    fn insert(&mut self, why: Why, to: Address) -> bool {
        let new = self.why.insert((why, to.clone()));
        if new {
            *self.addrs.entry(to).or_default() += 1;
        }
        new
    }

    /// `why` gives `a` no more; whether it did.
    fn remove(&mut self, why: Why, a: &Address) -> bool {
        if !self.why.remove(&(why, a.clone())) {
            return false;
        }
        if let Some(n) = self.addrs.get_mut(a) {
            *n -= 1;
            if *n == 0 {
                self.addrs.remove(a);
            }
        }
        true
    }

    /// The addresses `why` gives.
    fn given(&self, why: Why) -> Vec<Address> {
        self.why.iter().filter(|x| x.0 == why).map(|x| x.1.clone()).collect()
    }
}

/// What the node may dial for each unit it syncs: the product's reads `Engine::dial_peers`
/// through memo effects (`NodePeers`); a test's a table.
pub trait Peers {
    /// The units whose dial peers may have moved since the last call, those that left the
    /// sync set included.
    fn due(&mut self) -> Vec<Unit>;
    /// S's dial peers now (empty: S is not synced).
    fn peers(&mut self, s: &Unit) -> Arc<Vec<DialHint>>;
}

/// The memo effects the product's `Peers` settles: the sync set, and per unit its dial peers.
#[derive(Clone)]
pub struct PeersFx {
    set: crate::set::SyncsFollow,
    peers: Effects<Unit, Arc<Vec<DialHint>>>,
    /// Redeem's dial hints (`Redemptions::dial_hints`), read again only as they move.
    hints: Effects<(), Arc<Vec<DialHint>>>,
    /// Per name known, whether somebody is still to be shown there (`Opens::lacks`).
    pub lacks: Effects<Name, bool>,
}

impl Default for PeersFx {
    fn default() -> PeersFx {
        let mut hints = Effects::new("dial hints");
        hints.want(());
        PeersFx { set: crate::set::SyncsFollow::default(), peers: Effects::new("dial peers"), hints, lacks: Effects::new("dials: names to meet") }
    }
}

impl PeersFx {
    /// Redeem's dial hints when they moved since the last call (`hints` computes them).
    pub fn hints_moved(&mut self, hints: impl FnOnce() -> Vec<DialHint>) -> Option<Arc<Vec<DialHint>>> {
        if self.hints.due().is_empty() {
            return None;
        }
        self.hints.settle(&(), || Arc::new(hints())).map(|(_, v)| v)
    }
}

impl std::fmt::Debug for PeersFx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PeersFx")
    }
}

/// The product's `Peers`: the engine's facade over the units this node syncs (the store's). A
/// part not built answers as if nothing were.
pub struct NodePeers<'a> {
    pub engine: &'a mut Engine,
    pub store: &'a crate::store::Store,
    pub fx: &'a mut PeersFx,
}

fn dial_peers(engine: &mut Engine, store: &crate::store::Store, s: &Unit) -> Arc<Vec<DialHint>> {
    let r = engine.dial_peers(s).local();
    r.or_fail(engine, store).unwrap_or_default()
}

impl Peers for NodePeers<'_> {
    fn due(&mut self) -> Vec<Unit> {
        let mut out = Vec::new();
        for (s, _, now) in self.fx.set.settle(self.store) {
            match now {
                Some(_) => self.fx.peers.want(s),
                None => {
                    self.fx.peers.unwant(&s);
                    out.push(s);
                }
            }
        }
        for s in self.fx.peers.due() {
            let (engine, store) = (&mut *self.engine, self.store);
            if self.fx.peers.settle(&s, || dial_peers(engine, store, &s)).is_some() {
                out.push(s);
            }
        }
        out
    }

    fn peers(&mut self, s: &Unit) -> Arc<Vec<DialHint>> {
        if !self.fx.peers.wants(s) {
            return Arc::default();
        }
        dial_peers(self.engine, self.store, s)
    }
}

/// Work done, counted (tests: scaling by counting work).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Candidates touched (scheduled, moved, dialed, given up).
    pub touched: u64,
    /// Dials made.
    pub dials: u64,
}

/// The node's dial state.
#[derive(Clone, Debug, Default)]
pub struct Dials {
    cands: BTreeMap<Id, Cand>,
    due: BTreeSet<(Place, Id)>,
    timer: BTreeSet<(Mono, Id)>,
    /// Connections this node dialed, to their candidate and where they went.
    conns: BTreeMap<ConnId, (Id, Address)>,
    in_flight: BTreeSet<ConnId>,
    /// The candidates of each name: those it is looked for at, and those with none it was found at.
    of_name: BTreeMap<Name, BTreeSet<Id>>,
    /// The names known that came or went since the last read, and those where nobody more is to be shown.
    renamed: BTreeSet<Name>,
    met: BTreeSet<Name>,
    /// Connections this node dialed whose shared set has a member.
    sharing: BTreeSet<ConnId>,
    /// Quiet candidates: due after the next change.
    quiet: BTreeSet<Id>,
    /// Each unit's dial peers as last applied.
    by_sync: BTreeMap<Unit, Arc<Vec<DialHint>>>,
    configured: Vec<(Option<Name>, Address)>,
    hinted: Vec<DialHint>,
    discovered: VecDeque<[u8; 32]>,
    next_conn: u64,
    /// This node's own dialable key: never dialed.
    own: Option<[u8; 32]>,
    work: Work,
}

impl Dials {
    /// This node's own key: never a candidate.
    pub fn set_node(&mut self, key: Option<[u8; 32]>) {
        self.own = key;
        for id in key.into_iter().flat_map(|k| self.at_key(&k)).collect::<Vec<_>>() {
            for (w, a) in self.cands.get(&id).map(|c| c.why.clone()).unwrap_or_default() {
                self.withdraw(w, id.1, &a, Mono(0));
            }
        }
    }

    /// The candidates of transport key `key`, the one with no name first.
    fn at_key(&self, key: &[u8; 32]) -> Vec<Id> {
        self.cands.range((*key, None)..=(*key, Some([0xff; 32]))).map(|x| *x.0).collect()
    }

    /// The candidate with no name whose addresses serve `id` too.
    fn bare(&self, id: &Id) -> Option<&Cand> {
        self.cands.get(&(id.0, None)).filter(|_| id.1.is_some())
    }

    /// The addresses in a turn of `id`: its own, then those its key has by no name.
    fn turn(&self, id: &Id) -> usize {
        let Some(c) = self.cands.get(id) else { return 0 };
        c.addrs.len() + self.bare(id).map_or(0, |b| b.addrs.keys().filter(|a| !c.addrs.contains_key(*a)).count())
    }

    /// Where `id`'s next dial goes: the address of its best reason, then after each failed dial the
    /// next of its other addresses (at once, `end`), so an address that does not answer (a stale dial
    /// list) never hides one that does (a configured address). O(distinct addresses), of the first O(1).
    fn address(&self, id: &Id) -> Option<Address> {
        let (c, bare) = (self.cands.get(id)?, self.bare(id));
        let first = &c.why.first()?.1;
        let turn = if c.failed == 0 { 0 } else { c.failed % self.turn(id).max(1) };
        match turn {
            0 => Some(first.clone()),
            _ => c.addrs.keys().filter(|a| *a != first).chain(bare.into_iter().flat_map(|b| b.addrs.keys()).filter(|a| !c.addrs.contains_key(*a))).nth(turn - 1).cloned(),
        }
    }

    /// `to` is a candidate for `why`, looked for by `name`; a new candidate or a new address for it is a change for it.
    pub fn offer(&mut self, why: Why, name: Option<Name>, to: Address, now: Mono) {
        if Some(to.key) == self.own {
            return;
        }
        let id = (to.key, name);
        let at = if name.is_some() { vec![id] } else { self.at_key(&id.0).into_iter().chain([id]).collect() };
        let before: Vec<(Id, Option<Address>)> = at.into_iter().map(|x| (x, self.address(&x))).collect();
        let new = !self.cands.contains_key(&id);
        let c = self.cands.entry(id).or_insert_with(|| Cand { why: BTreeSet::new(), addrs: BTreeMap::new(), state: State::Idle, found: None, last: None, quiet: false, failed: 0, wait: None });
        // a node is found at one address, the last
        let found = if why == Why::Discovered { c.given(why) } else { Vec::new() };
        for a in found.iter().filter(|a| **a != to) {
            c.remove(why, a);
        }
        if !c.insert(why, to) {
            return;
        }
        if new && let Some(n) = name {
            self.of_name.entry(n).or_default().insert(id);
            self.renamed.insert(n);
            // the candidate of its key with no name gives way, and any other has a name more to look for
            self.unwait(&(id.0, None));
            let bare: Vec<Id> = self.quiet.iter().filter(|x| x.1.is_none()).copied().collect();
            bare.into_iter().for_each(|x| self.woken(x, now));
        }
        if why == Why::Discovered && found.is_empty() {
            self.discovered.push_back(id.0);
            if self.discovered.len() > DISCOVERED_KEEP
                && let Some(old) = self.discovered.pop_front()
            {
                for a in self.cands.get(&(old, None)).map(|c| c.given(why)).unwrap_or_default() {
                    self.withdraw(why, None, &a, now);
                }
            }
        }
        for (x, was) in before {
            if self.address(&x) != was {
                // an address it was not dialed at: due at once
                if let Some(c) = self.cands.get_mut(&x) {
                    c.last = None;
                }
                self.woken(x, now);
            } else {
                self.schedule(x, now);
            }
        }
    }

    /// `id` waits for a change no more.
    fn woken(&mut self, id: Id, now: Mono) {
        self.quiet.remove(&id);
        if let Some(c) = self.cands.get_mut(&id) {
            c.quiet = false;
        }
        self.schedule(id, now);
    }

    /// `a` is no longer given by `why`; a candidate with no reason left is forgotten once idle.
    pub fn withdraw(&mut self, why: Why, name: Option<Name>, a: &Address, now: Mono) {
        let id = (a.key, name);
        if !self.cands.get_mut(&id).is_some_and(|c| c.remove(why, a)) {
            return;
        }
        self.work.touched += 1;
        let Some(c) = self.cands.get(&id) else { return };
        if c.state == State::Idle {
            if c.why.is_empty() {
                return self.forget(&id, now);
            }
            // its priority may have moved
            self.unwait(&id);
            self.schedule(id, now);
        }
    }

    /// The configured addresses are now `addrs`.
    pub fn configure(&mut self, addrs: &[(Option<Name>, Address)], now: Mono) {
        if self.configured == addrs {
            return;
        }
        let old = std::mem::replace(&mut self.configured, addrs.to_vec());
        self.readdress(Why::Configured, old.into_iter().collect(), addrs.iter().cloned().collect(), now);
    }

    /// Redeem's dial hints are now `hints`.
    pub fn hint(&mut self, hints: &[DialHint], now: Mono) {
        if self.hinted == hints {
            return;
        }
        let old = std::mem::replace(&mut self.hinted, hints.to_vec());
        self.readdress(Why::Hint, old.iter().flat_map(places).collect(), hints.iter().flat_map(places).collect(), now);
    }

    /// Applies the units whose dial peers moved.
    pub fn settle_peers(&mut self, src: &mut impl Peers, now: Mono) {
        for s in src.due() {
            let new = src.peers(&s);
            let old = if new.is_empty() { self.by_sync.remove(&s) } else { self.by_sync.insert(s, new.clone()) }.unwrap_or_default();
            self.readdress(Why::Sync(s), old.iter().flat_map(places).collect(), new.iter().flat_map(places).collect(), now);
        }
    }

    /// The places for `why` moved from `old` to `new`.
    fn readdress(&mut self, why: Why, old: BTreeSet<(Option<Name>, Address)>, new: BTreeSet<(Option<Name>, Address)>, now: Mono) {
        // what went goes first, so that an address in its place counts as a new one
        for (n, a) in old.difference(&new) {
            self.withdraw(why, *n, a, now);
        }
        for (n, a) in new.difference(&old) {
            self.offer(why, *n, a.clone(), now);
        }
    }

    /// A change this node knows of that could make a peer share something: every quiet
    /// candidate is due again, `REDIAL_MS` after its last dial at the soonest. A link or locator
    /// followed anew (`redeemed`): every quiet and every hinted candidate is due at once, or at once
    /// when its dial or connection of now ends.
    pub fn changed(&mut self, now: Mono, redeemed: bool) {
        let hinted: Vec<Id> = if redeemed { self.hinted.iter().map(|h| (h.dialable, Some(h.name))).collect() } else { Vec::new() };
        for id in self.quiet.clone().into_iter().chain(hinted) {
            if redeemed && let Some(c) = self.cands.get_mut(&id) {
                // one dialed or connected already is due at once when that ends: it may fail or be
                // closed for what came before the redemption
                c.last = None;
            }
            self.woken(id, now);
        }
    }

    /// The names known that came or went since the last call, each with whether it is known.
    pub fn renamed(&mut self) -> Vec<(Name, bool)> {
        std::mem::take(&mut self.renamed).into_iter().map(|n| (n, self.known(&n))).collect()
    }

    fn known(&self, n: &Name) -> bool {
        self.of_name.get(n).is_some_and(|x| x.iter().any(|id| id.1.is_some()))
    }

    /// Whether anybody of this node's is still to be shown at `name` (`lacks`): its candidates are dialed while so.
    pub fn cover(&mut self, name: Name, lacks: bool, now: Mono) {
        let moved = if lacks { self.met.remove(&name) } else { self.met.insert(name) };
        if !moved {
            return;
        }
        for id in self.of_name.get(&name).cloned().unwrap_or_default() {
            match lacks {
                true => self.woken(id, now),
                false => self.schedule(id, now),
            }
        }
    }

    /// What `conn`, dialed by this node, looks for: the name it was dialed by, or every name known.
    pub fn seeks(&self, conn: ConnId) -> Vec<Name> {
        match self.conns.get(&conn) {
            Some(((_, Some(n)), _)) => vec![*n],
            Some(_) => self.of_name.keys().filter(|n| self.known(n)).copied().collect(),
            None => Vec::new(),
        }
    }

    /// Whoever goes by `name` was found on `conn`; `shown`: one of this node's actors was shown there, so that its
    /// candidate is free for another.
    pub fn found(&mut self, conn: ConnId, name: Name, shown: bool, now: Mono) {
        let Some((id, _)) = self.conns.get(&conn).cloned() else { return };
        let Some(c) = self.cands.get_mut(&id) else { return };
        if id.1.is_none() && c.found != Some(name) {
            let was = c.found.replace(name);
            self.unlist(was, &id);
            self.of_name.entry(name).or_default().insert(id);
        }
        if shown && let Some(c) = self.cands.get_mut(&id).filter(|c| c.state == State::Up(conn)) {
            c.state = State::Idle;
            c.failed = 0;
            self.schedule(id, now);
        }
    }

    /// The time is `now`: candidates whose pause ended are due.
    pub fn tick(&mut self, now: Mono) {
        while let Some((at, id)) = self.timer.first().copied().filter(|(at, _)| *at <= now) {
            self.timer.remove(&(at, id));
            self.work.touched += 1;
            if let Some(c) = self.cands.get_mut(&id) {
                let p = c.place();
                c.wait = Some(Wait::Due(p));
                self.due.insert((p, id));
            }
        }
    }

    /// The dials to make now, best first, while fewer than `max_peers` nodes dialed share
    /// something or are being dialed: each is numbered here and is `Dialing` until it is up or
    /// ends.
    pub fn dial(&mut self, now: Mono, max_peers: usize) -> Vec<(ConnId, Address)> {
        let mut out = Vec::new();
        while self.room(max_peers) > 0 {
            let Some((_, id)) = self.due.pop_first() else { break };
            let to = self.address(&id);
            let nameless = id.1.is_none() && self.of_name.keys().all(|n| !self.known(n));
            let Some(c) = self.cands.get_mut(&id) else { continue };
            c.wait = None;
            if nameless {
                // nothing to look for there until a name is known
                c.quiet = true;
                self.quiet.insert(id);
                continue;
            }
            let Some(to) = to else { continue };
            self.next_conn += 1;
            let conn = ConnId(self.next_conn);
            c.state = State::Dialing(conn);
            c.last = Some(now);
            self.conns.insert(conn, (id, to.clone()));
            self.in_flight.insert(conn);
            self.work.touched += 1;
            self.work.dials += 1;
            out.push((conn, to));
        }
        out
    }

    /// Dials this node may still make: `max_peers` less the nodes it dialed that share something and
    /// the dials in flight (spec/sync-opens.md §1 Whom to dial: never candidates).
    ///
    /// Invariant (security): nobody but this node takes a slot. A stranger shares something for the asking, as a
    /// thing this node wants is named to every peer, so one that dialed in often enough would leave it dialing nobody.
    pub fn room(&self, max_peers: usize) -> usize {
        let keys: BTreeSet<&[u8; 32]> = self.sharing.iter().filter_map(|c| self.conns.get(c)).map(|x| &x.0.0).collect();
        max_peers.saturating_sub(keys.len() + self.in_flight.len())
    }

    /// A connection this node dialed is up.
    pub fn up(&mut self, conn: ConnId) {
        self.in_flight.remove(&conn);
        if let Some(c) = self.conns.get(&conn).and_then(|k| self.cands.get_mut(&k.0)) {
            c.state = State::Up(conn);
        }
    }

    /// A connection ended (or a dial failed): its candidate is idle again, due by the redial
    /// rule. `quiet`: nothing is to be had there until a change (keep or close, spec/sync-opens.md §1).
    pub fn ended(&mut self, conn: ConnId, quiet: bool, now: Mono) {
        self.in_flight.remove(&conn);
        self.sharing.remove(&conn);
        let Some((id, _)) = self.conns.remove(&conn) else { return };
        let turn = self.turn(&id).max(1);
        let Some(c) = self.cands.get_mut(&id) else { return };
        if c.state == State::Dialing(conn) {
            c.failed = c.failed.wrapping_add(1);
            // the next address of this turn goes at once; the turn's end waits as any
            if c.failed % turn != 0 {
                c.last = None;
            }
        }
        if matches!(c.state, State::Dialing(x) | State::Up(x) if x != conn) {
            return;
        }
        c.quiet = quiet;
        c.state = State::Idle;
        if c.why.is_empty() {
            self.forget(&id, now);
        } else {
            self.schedule(id, now);
        }
    }

    /// Candidate `id`, idle with no reason left, goes.
    fn forget(&mut self, id: &Id, now: Mono) {
        self.unwait(id);
        self.quiet.remove(id);
        let Some(c) = self.cands.remove(id) else { return };
        self.unlist(id.1.or(c.found), id);
        if let Some(n) = id.1 {
            self.renamed.insert(n);
            // the last name of its key gone, its addresses with no name are a candidate again
            self.schedule((id.0, None), now);
        }
    }

    fn unlist(&mut self, name: Option<Name>, id: &Id) {
        let Some(name) = name else { return };
        if let Some(x) = self.of_name.get_mut(&name) {
            x.remove(id);
            if x.is_empty() {
                self.of_name.remove(&name);
                self.met.remove(&name);
            }
        }
    }

    /// An idle candidate waits for its next dial: a quiet one for a change; else at once if never
    /// dialed, else `REDIAL_MS` after its last dial. One of a name met waits for nothing (`cover` wakes it), nor does one
    /// with no name whose key has some.
    fn schedule(&mut self, id: Id, now: Mono) {
        let Some(c) = self.cands.get(&id) else { return };
        if c.state != State::Idle || c.why.is_empty() {
            return;
        }
        if c.quiet {
            if self.quiet.insert(id) {
                self.work.touched += 1;
            }
            return self.unwait(&id);
        }
        if id.1.or(c.found).is_some_and(|n| self.met.contains(&n)) || id.1.is_none() && self.at_key(&id.0).len() > 1 {
            return self.unwait(&id);
        }
        let at = c.last.map_or(Mono(0), |t| t.after(REDIAL_MS));
        let wait = if at <= now { Wait::Due(c.place()) } else { Wait::At(at) };
        if c.wait == Some(wait) {
            return;
        }
        self.unwait(&id);
        self.work.touched += 1;
        if let Some(c) = self.cands.get_mut(&id) {
            c.wait = Some(wait);
        }
        match wait {
            Wait::Due(r) => self.due.insert((r, id)),
            Wait::At(t) => self.timer.insert((t, id)),
        };
    }

    fn unwait(&mut self, id: &Id) {
        match self.cands.get_mut(id).and_then(|c| c.wait.take()) {
            Some(Wait::Due(r)) => drop(self.due.remove(&(r, *id))),
            Some(Wait::At(t)) => drop(self.timer.remove(&(t, *id))),
            None => {}
        }
    }

    /// Whether a connection's shared set has a member (opens' word after each member moved): of one this node
    /// dialed, which takes a slot by it.
    pub fn sharing(&mut self, conn: ConnId, shares: bool) {
        if shares && self.conns.contains_key(&conn) {
            self.sharing.insert(conn);
        } else {
            self.sharing.remove(&conn);
        }
    }

    /// When a waiting candidate is next due.
    pub fn next_wake(&self) -> Option<Mono> {
        self.timer.first().map(|(at, _)| *at)
    }

    /// Where candidate `id` stands (`None`: not a candidate).
    pub fn state(&self, id: &Id) -> Option<State> {
        self.cands.get(id).map(|c| c.state)
    }

    /// The connections this node dialed, up or in flight.
    pub fn dialed_conns(&self) -> Vec<ConnId> {
        self.conns.keys().copied().collect()
    }

    /// The address a dialed connection went to (while it is up or in flight).
    pub fn dialed_to(&self, conn: ConnId) -> Option<Address> {
        self.conns.get(&conn).map(|x| x.1.clone())
    }

    /// Tests only: why transport key `key` is dialed, whatever the name.
    #[doc(hidden)]
    pub fn why(&self, key: &[u8; 32]) -> BTreeSet<Why> {
        self.at_key(key).iter().filter_map(|id| self.cands.get(id)).flat_map(|c| c.why.iter().map(|x| x.0)).collect()
    }

    /// Tests only: candidates kept, and the work counted so far.
    #[doc(hidden)]
    pub fn len(&self) -> usize {
        self.cands.len()
    }

    #[doc(hidden)]
    pub fn is_empty(&self) -> bool {
        self.cands.is_empty()
    }

    #[doc(hidden)]
    pub fn work(&self) -> Work {
        self.work
    }
}
