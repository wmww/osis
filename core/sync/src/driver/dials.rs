//! Whom the node dials and when (spec/sync-opens.md §1 Where to dial, Whom to dial, Redial, Dial
//! timeout, One connection per pair).
//!
//! A **candidate** is a transport key: an address says where a key is, whoever gives it, and who is behind the key is
//! proved as it is dialed. It has reasons (`Why`), each with the address and the name it gives: the dial peers of a unit
//! this node syncs (`Engine::dial_peers`), redeem's hints (`Redemptions::dial_hints`), configured addresses, and
//! discovery, which gives no name. A dial looks for every name of its key that is due (`Target`); of a key with none, for
//! every name known. Reasons are priorities, never a filter on what opens: they order the dials, nothing else.
//!
//! Two waits, and a candidate is due once an address and a name of it are:
//! - An **address** whose dial failed is left for `REDIAL_MS` after that dial, whatever name it was for. All others of the
//!   key go at once, as one that answers nothing is not told from one that is slow. The first that comes up serves, and
//!   the dials beside it end. Where slots are few, first comes the address that last came up, then the longest undialed,
//!   then that of the best reason; and a dial beside another of its key gives its slot up to a due key that has none
//!   (`yields`).
//! - A **name** is looked for while somebody of this node's is to be shown there (`Opens::lacks`, `cover`), by whichever
//!   key, and each is shown there again only `REDIAL_MS` after the dial that last did: so whoever comes to be shown goes
//!   at once, as one that joined by a link does once the link's actor is done. A name looked for in vain waits as long;
//!   one passed over for another found there does not. One whose connection closed sharing nothing (keep or close), or
//!   that was not there, is **quiet**: due only after a change this node knows of that could make a peer share something
//!   (`Opens::changed_end` moved, or a link or locator followed anew: `Redemptions::follows`), and no sooner.
//!
//! A link or locator followed anew dials every hinted and every quiet candidate at once (`changed`), one being dialed
//! once that ends: a redemption is its user's, and waits on whoever may answer it. Dials go out while fewer than
//! `max_peers` keys it dialed share something or are being dialed, by priority, then the longest undialed first (no
//! candidate starves the others of slots). Connections others made take none of them.
//!
//! Work follows change: the due candidates wait in priority order, the waiting ones by time; a step with nothing due
//! touches no candidate.

use crate::opens::Name;
use crate::types::{ConnId, FromEngine, OrFail, Unit};
use osis_base::memo::Effects;
use osis_base::{ActorId, Mono};
use osis_engine::Engine;
use osis_blob::{Address, DialHint};
use osis_proto::limits::MAX_SEEK_TAGS;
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

/// A transport key.
pub type Key = [u8; 32];

/// Which of this node's actors are to be shown at a name and are not; `None`: anybody, whoever is found there.
pub type Lacking = BTreeSet<Option<ActorId>>;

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
    /// Dials under way, the first of them.
    Dialing(ConnId),
    /// Up, with nobody found there yet.
    Up(ConnId),
}

/// What a dial of a candidate looks for: a name, or, as `None`, every name known.
#[derive(Clone, Debug, Default)]
struct Target {
    /// How many reasons give it; none for a name found where every one known was looked for.
    given: usize,
    /// The last dial that looked for it, but where somebody was shown there, or it was not reached.
    tried: Option<Mono>,
    /// Not there, or nothing shared with it: due only after a change.
    quiet: bool,
    /// Found on this connection, where nobody was shown to it yet: looked for on no other meanwhile.
    met: Option<ConnId>,
}

#[derive(Clone, Debug, Default)]
struct At {
    given: usize,
    /// The last dial there.
    last: Option<Mono>,
    /// It failed.
    failed: bool,
}

#[derive(Clone, Debug)]
struct Cand {
    /// Each reason with each address and name it gives: a dial list is written by many, so one entry hides no other.
    why: BTreeSet<(Why, Address, Option<Name>)>,
    addrs: BTreeMap<Address, At>,
    /// The address that last came up.
    good: Option<Address>,
    /// `None` counts while there is no other.
    targets: BTreeMap<Option<Name>, Target>,
    /// Its dials under way, each to an address of its own.
    dials: BTreeMap<ConnId, Address>,
    /// Up, with nobody found there yet: dialed no further meanwhile.
    up: Option<ConnId>,
    /// Its last dial.
    last: Option<Mono>,
    /// Where it waits for a dial more: due now (its place), or at a time.
    wait: Option<Wait>,
}

/// A due candidate's place: the fewest dials under way, then priority, then the longest undialed (never dialed first).
type Place = (usize, u8, u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wait {
    Due(Place),
    At(Mono),
}

fn after(t: Option<Mono>) -> Mono {
    t.map_or(Mono(0), |t| t.after(REDIAL_MS))
}

impl Cand {
    fn new() -> Cand {
        Cand { why: BTreeSet::new(), addrs: BTreeMap::new(), good: None, targets: BTreeMap::new(), dials: BTreeMap::new(), up: None, last: None, wait: None }
    }

    fn place(&self) -> Place {
        (self.dials.len(), self.why.first().map_or(u8::MAX, |x| x.0.rank()), self.last.map_or(0, |t| t.0.saturating_add(1)))
    }

    fn bare(&self) -> bool {
        self.targets.keys().all(|n| n.is_none())
    }

    fn state(&self) -> State {
        match (self.up, self.dials.keys().next()) {
            (Some(c), _) => State::Up(c),
            (None, Some(c)) => State::Dialing(*c),
            (None, None) => State::Idle,
        }
    }

    /// The address to dial at `now`, and else when one is due (none: each is being dialed).
    ///
    /// Invariant (security): the longest undialed goes first, so however many addresses others list for a key, each has
    /// its turn.
    fn address(&self, now: Mono) -> std::result::Result<&Address, Option<Mono>> {
        let best = self.why.first().map(|x| &x.1);
        let free = || self.addrs.iter().filter(|(a, _)| !self.dials.values().any(|x| x == *a)).map(|(a, x)| (a, x, if x.failed { after(x.last) } else { Mono(0) }));
        let next = free().filter(|x| x.2 <= now).min_by_key(|(a, x, _)| (self.good.as_ref() != Some(*a), x.last, best != Some(*a)));
        next.map(|x| x.0).ok_or_else(|| free().map(|x| x.2).min())
    }
}

/// A connection this node dialed.
#[derive(Clone, Debug)]
struct Dialed {
    key: Key,
    to: Address,
    at: Mono,
    /// What it looks for, once up.
    seeks: Vec<Option<Name>>,
    found: Option<Name>,
    /// A redemption began while it was being dialed: its failing does not hold the address back.
    again: bool,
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
    /// Per name known, who is still to be shown there (`Opens::lacks`).
    pub lacks: Effects<Name, Lacking>,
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
    cands: BTreeMap<Key, Cand>,
    due: BTreeSet<(Place, Key)>,
    timer: BTreeSet<(Mono, Key)>,
    conns: BTreeMap<ConnId, Dialed>,
    in_flight: BTreeSet<ConnId>,
    /// The names known, each with the keys it is given with, and those it was found at besides.
    names: BTreeMap<Name, BTreeSet<Key>>,
    found_at: BTreeMap<Name, BTreeSet<Key>>,
    /// The names known that came or went since the last read.
    renamed: BTreeSet<Name>,
    /// Who is to be shown at each, as last told (`cover`): before, anybody. And the last dial that showed each there.
    lacking: BTreeMap<Name, Lacking>,
    showed: BTreeMap<Name, BTreeMap<Option<ActorId>, Mono>>,
    /// Connections this node dialed whose shared set has a member.
    sharing: BTreeSet<ConnId>,
    /// Quiet targets: due after the next change.
    quiet: BTreeSet<(Key, Option<Name>)>,
    /// Each unit's dial peers as last applied.
    by_sync: BTreeMap<Unit, Arc<Vec<DialHint>>>,
    configured: Vec<(Option<Name>, Address)>,
    hinted: Vec<DialHint>,
    discovered: VecDeque<Key>,
    next_conn: u64,
    /// This node's own dialable key: never dialed.
    own: Option<Key>,
    work: Work,
}

impl Dials {
    /// This node's own key: never a candidate.
    pub fn set_node(&mut self, key: Option<Key>) {
        self.own = key;
        for (w, a, n) in key.and_then(|k| self.cands.get(&k)).map(|c| c.why.clone()).unwrap_or_default() {
            self.withdraw(w, n, &a, Mono(0));
        }
    }

    /// `to` is where its key is, for `why`, and `name` is looked for there.
    pub fn offer(&mut self, why: Why, name: Option<Name>, to: Address, now: Mono) {
        let key = to.key;
        if Some(key) == self.own {
            return;
        }
        // a node is discovered at one address, the last
        let before: Vec<Address> = match why {
            Why::Discovered => self.cands.get(&key).into_iter().flat_map(|c| &c.why).filter(|x| x.0 == why && x.1 != to).map(|x| x.1.clone()).collect(),
            _ => Vec::new(),
        };
        let c = self.cands.entry(key).or_insert_with(Cand::new);
        if !c.why.insert((why, to.clone(), name)) {
            return;
        }
        c.addrs.entry(to).or_default().given += 1;
        let t = c.targets.entry(name).or_default();
        t.given += 1;
        let new = t.given == 1;
        if new && let Some(n) = name {
            if self.names.entry(n).or_default().is_empty() {
                self.renamed.insert(n);
                // a name more to look for where there is none
                let bare: Vec<Key> = self.quiet.iter().filter(|x| x.1.is_none()).map(|x| x.0).collect();
                bare.into_iter().for_each(|k| self.woken(k, None, now));
            }
            self.names.entry(n).or_default().insert(key);
        }
        if why == Why::Discovered && before.is_empty() {
            self.discovered.push_back(key);
            if self.discovered.len() > DISCOVERED_KEEP
                && let Some(old) = self.discovered.pop_front()
            {
                self.undiscover(&old, now);
            }
        }
        for a in before {
            self.withdraw(why, None, &a, now);
        }
        self.schedule(key, now);
    }

    fn undiscover(&mut self, key: &Key, now: Mono) {
        let gone: Vec<Address> = self.cands.get(key).into_iter().flat_map(|c| &c.why).filter(|x| x.0 == Why::Discovered).map(|x| x.1.clone()).collect();
        gone.iter().for_each(|a| self.withdraw(Why::Discovered, None, a, now));
    }

    /// `name` at `key` waits for a change no more.
    fn woken(&mut self, key: Key, name: Option<Name>, now: Mono) {
        self.quiet.remove(&(key, name));
        if let Some(t) = self.cands.get_mut(&key).and_then(|c| c.targets.get_mut(&name)) {
            t.quiet = false;
        }
        self.schedule(key, now);
    }

    /// `a` is no longer given by `why`; a candidate with no reason left is forgotten once idle.
    pub fn withdraw(&mut self, why: Why, name: Option<Name>, a: &Address, now: Mono) {
        let Some(c) = self.cands.get_mut(&a.key) else { return };
        if !c.why.remove(&(why, a.clone(), name)) {
            return;
        }
        self.work.touched += 1;
        if let Some(x) = c.addrs.get_mut(a) {
            x.given -= 1;
            if x.given == 0 {
                c.addrs.remove(a);
                c.good.take_if(|g| g == a);
            }
        }
        if let Some(t) = c.targets.get_mut(&name) {
            t.given -= 1;
            if t.given == 0 {
                self.untarget(a.key, name, now);
            }
        }
        self.settled(a.key, now);
    }

    /// `name` is looked for at `key` no more; one no key is given with any more, nowhere.
    fn untarget(&mut self, key: Key, name: Option<Name>, now: Mono) {
        self.quiet.remove(&(key, name));
        if let Some(c) = self.cands.get_mut(&key) {
            c.targets.remove(&name);
        }
        let Some(n) = name else { return };
        drop_from(&mut self.found_at, &n, &key);
        if self.names.get(&n).is_some_and(|x| x.contains(&key)) && drop_from(&mut self.names, &n, &key) {
            self.lacking.remove(&n);
            self.showed.remove(&n);
            self.renamed.insert(n);
            for k in self.found_at.get(&n).cloned().unwrap_or_default() {
                self.untarget(k, name, now);
                self.schedule(k, now);
            }
        }
    }

    /// Candidate `key` lost a reason or came to rest.
    fn settled(&mut self, key: Key, now: Mono) {
        let Some(c) = self.cands.get(&key) else { return };
        if !c.why.is_empty() {
            return self.schedule(key, now);
        }
        if c.state() != State::Idle {
            return self.unwait(&key);
        }
        for n in c.targets.keys().copied().collect::<Vec<_>>() {
            self.untarget(key, n, now);
        }
        self.unwait(&key);
        self.cands.remove(&key);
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
        // what comes comes first, so that what stands under both keeps how it stands
        for (n, a) in new.difference(&old) {
            self.offer(why, *n, a.clone(), now);
        }
        for (n, a) in old.difference(&new) {
            self.withdraw(why, *n, a, now);
        }
    }

    /// A change this node knows of that could make a peer share something: every quiet name is looked for again,
    /// `REDIAL_MS` after its last dial at the soonest. A link or locator followed anew (`redeemed`): every quiet and
    /// every hinted one at once, or once its dial of now fails.
    pub fn changed(&mut self, now: Mono, redeemed: bool) {
        let hinted: Vec<(Key, Option<Name>)> = if redeemed { self.hinted.iter().map(|h| (h.dialable, Some(h.name))).collect() } else { Vec::new() };
        for (key, n) in self.quiet.clone().into_iter().chain(hinted) {
            if redeemed && let Some(c) = self.cands.get_mut(&key) {
                c.addrs.values_mut().for_each(|a| a.failed = false);
                for x in c.dials.keys() {
                    self.conns.entry(*x).and_modify(|d| d.again = true);
                }
                if let Some(t) = c.targets.get_mut(&n) {
                    t.tried = None;
                }
                n.map(|n| self.showed.remove(&n));
            }
            self.woken(key, n, now);
        }
    }

    /// The names known that came or went since the last call, each with whether it is known.
    pub fn renamed(&mut self) -> Vec<(Name, bool)> {
        std::mem::take(&mut self.renamed).into_iter().map(|n| (n, self.names.contains_key(&n))).collect()
    }

    /// Who is still to be shown at `name`: it is looked for while there is any.
    pub fn cover(&mut self, name: Name, lacks: Lacking, now: Mono) {
        // one shown there before is no change: what it shared, if anything, is known
        let new = lacks.iter().any(|a| self.showed.get(&name).is_none_or(|x| !x.contains_key(a)));
        if self.lacking.insert(name, lacks.clone()) == Some(lacks) {
            return;
        }
        let keys: BTreeSet<Key> = [&self.names, &self.found_at].iter().filter_map(|x| x.get(&name)).flatten().copied().collect();
        for key in keys {
            match new {
                true => self.woken(key, Some(name), now),
                false => self.schedule(key, now),
            }
        }
    }

    /// The names `conn`, dialed by this node, looks for.
    pub fn seeks(&self, conn: ConnId) -> Vec<Name> {
        match self.conns.get(&conn) {
            Some(d) if d.seeks == [None] => self.names.keys().copied().collect(),
            Some(d) => d.seeks.iter().copied().flatten().collect(),
            None => Vec::new(),
        }
    }

    /// Whoever goes by `name` was found on `conn`; `shown`: whom of this node's was shown there, once one was. The other
    /// names it looked for were passed over: its candidate is free for them from here, whoever is shown on `conn` and when.
    pub fn found(&mut self, conn: ConnId, name: Name, shown: Option<ActorId>, now: Mono) {
        let Some(d) = self.conns.get_mut(&conn) else { return };
        d.found = Some(name);
        let (key, at) = (d.key, d.at);
        let Some(c) = self.cands.get_mut(&key) else { return };
        if d.seeks == [None] {
            let t = Target { given: 0, tried: Some(at), quiet: false, met: None };
            c.targets.entry(Some(name)).or_insert(t);
            self.found_at.entry(name).or_default().insert(key);
        } else {
            for n in d.seeks.iter().filter(|n| **n != Some(name)) {
                if let Some(t) = c.targets.get_mut(n) {
                    t.tried = None;
                }
            }
        }
        d.seeks = vec![Some(name)];
        if let Some(t) = c.targets.get_mut(&Some(name)) {
            t.met = shown.is_none().then_some(conn);
            if shown.is_some() {
                t.tried = None;
            }
        }
        c.up.take_if(|x| *x == conn);
        if let Some(own) = shown {
            self.showed.entry(name).or_default().extend([(Some(own), at), (None, at)]);
        }
        self.settled(key, now);
    }

    /// The time is `now`: candidates whose pause ended are due.
    pub fn tick(&mut self, now: Mono) {
        while let Some((at, key)) = self.timer.first().copied().filter(|(at, _)| *at <= now) {
            self.timer.remove(&(at, key));
            self.work.touched += 1;
            if let Some(c) = self.cands.get_mut(&key) {
                let p = c.place();
                c.wait = Some(Wait::Due(p));
                self.due.insert((p, key));
            }
        }
    }

    /// The dials to end now, each forgotten here, for due keys that have none under way and no slot: of the keys with
    /// most, the newest.
    ///
    /// Invariant (security): a key's oldest dial ends for no other, and the rest hold no key back. So many addresses for
    /// one key take from the others no more than one address does.
    pub fn yields(&mut self, now: Mono, max_peers: usize) -> Vec<ConnId> {
        let first = self.due.iter().take_while(|(p, _)| p.0 == 0).take(max_peers).count();
        let mut out = Vec::new();
        for _ in self.room(max_peers)..first {
            let most = self.in_flight.iter().filter_map(|c| self.conns.get(c)).map(|d| d.key).filter_map(|k| Some((self.cands.get(&k)?.dials.len(), k))).max();
            let Some((_, key)) = most.filter(|x| x.0 > 1) else { break };
            let Some((conn, _)) = self.cands.get_mut(&key).and_then(|c| c.dials.pop_last()) else { break };
            self.conns.remove(&conn);
            self.in_flight.remove(&conn);
            self.schedule(key, now);
            out.push(conn);
        }
        out
    }

    /// The dials to make now, best first, while fewer than `max_peers` nodes dialed share
    /// something or are being dialed: each is numbered here and under way until it is up or
    /// ends. One key may have several, each to another address.
    pub fn dial(&mut self, now: Mono, max_peers: usize) -> Vec<(ConnId, Address)> {
        let mut out = Vec::new();
        while self.room(max_peers) > 0 {
            let Some((_, key)) = self.due.pop_first() else { break };
            let Some(c) = self.cands.get_mut(&key) else { continue };
            c.wait = None;
            if c.bare() && self.names.is_empty() {
                // nothing to look for there until a name is known
                self.hush(key, None);
                continue;
            }
            let Ok(to) = c.address(now).cloned() else { continue };
            self.next_conn += 1;
            let conn = ConnId(self.next_conn);
            c.dials.insert(conn, to.clone());
            c.last = Some(now);
            if let Some(a) = c.addrs.get_mut(&to) {
                a.last = Some(now);
            }
            self.conns.insert(conn, Dialed { key, to: to.clone(), at: now, seeks: Vec::new(), found: None, again: false });
            self.in_flight.insert(conn);
            self.work.touched += 1;
            self.work.dials += 1;
            out.push((conn, to));
            self.schedule(key, now);
        }
        out
    }

    /// Dials this node may still make: `max_peers` less the nodes it dialed that share something and
    /// the dials in flight (spec/sync-opens.md §1 Whom to dial: never candidates).
    ///
    /// Invariant (security): nobody but this node takes a slot. A stranger shares something for the asking, as a
    /// thing this node wants is named to every peer, so one that dialed in often enough would leave it dialing nobody.
    pub fn room(&self, max_peers: usize) -> usize {
        let keys: BTreeSet<&Key> = self.sharing.iter().filter_map(|c| self.conns.get(c)).map(|x| &x.key).collect();
        max_peers.saturating_sub(keys.len() + self.in_flight.len())
    }

    /// A connection this node dialed is up: it looks for each name of its key that is due by now, those that came
    /// meanwhile too. The other dials of the key, which are to end: this one serves, and they are forgotten here.
    pub fn up(&mut self, conn: ConnId, now: Mono) -> Vec<ConnId> {
        self.in_flight.remove(&conn);
        let Some(key) = self.conns.get(&conn).map(|d| d.key) else { return Vec::new() };
        let mut seeks: Vec<(Mono, Option<Name>)> = self.looked_for(&key).filter(|x| x.1 <= now).map(|(n, at)| (at, n)).collect();
        // the listener answers to the first it knows: whom it was asked for the longest ago
        seeks.sort();
        seeks.truncate(MAX_SEEK_TAGS);
        let Some(d) = self.conns.get_mut(&conn) else { return Vec::new() };
        d.seeks = seeks.into_iter().map(|x| x.1).collect();
        let Some(c) = self.cands.get_mut(&key) else { return Vec::new() };
        for n in &d.seeks {
            if let Some(t) = c.targets.get_mut(n) {
                t.tried = Some(d.at);
            }
        }
        c.up = Some(conn);
        if let Some(a) = c.addrs.get_mut(&d.to) {
            a.failed = false;
            c.good = Some(d.to.clone());
        }
        let others: Vec<ConnId> = std::mem::take(&mut c.dials).into_keys().filter(|x| *x != conn).collect();
        for x in &others {
            self.conns.remove(x);
            self.in_flight.remove(x);
        }
        self.unwait(&key);
        others
    }

    /// A connection ended (or a dial failed): its candidate is idle again, due by the redial
    /// rule. `quiet`: nothing is to be had there until a change (keep or close, spec/sync-opens.md §1).
    pub fn ended(&mut self, conn: ConnId, quiet: bool, now: Mono) {
        self.in_flight.remove(&conn);
        self.sharing.remove(&conn);
        let Some(d) = self.conns.remove(&conn) else { return };
        let Some(c) = self.cands.get_mut(&d.key) else { return };
        if c.dials.remove(&conn).is_some() {
            // nobody was looked for: it says something of the address alone
            c.good.take_if(|g| *g == d.to);
            if let Some(a) = c.addrs.get_mut(&d.to) {
                (a.last, a.failed) = (Some(d.at), !d.again);
            }
        }
        c.up.take_if(|x| *x == conn);
        if let Some(t) = c.targets.get_mut(&d.found) {
            t.met.take_if(|x| *x == conn);
        }
        if quiet {
            for n in d.seeks {
                // a name found where all were looked for, and not there now: all are again
                let unfound = d.found.is_none() && self.cands.get(&d.key).and_then(|c| c.targets.get(&n)).is_some_and(|t| n.is_some() && t.given == 0);
                if unfound { self.untarget(d.key, n, now) } else { self.hush(d.key, n) }
            }
        }
        self.settled(d.key, now);
    }

    /// `name` at `key` waits for a change.
    fn hush(&mut self, key: Key, name: Option<Name>) {
        if let Some(t) = self.cands.get_mut(&key).and_then(|c| c.targets.get_mut(&name)) {
            t.quiet = true;
            if self.quiet.insert((key, name)) {
                self.work.touched += 1;
            }
        }
    }

    /// What is looked for at `key`, each with when it is due.
    fn looked_for(&self, key: &Key) -> impl Iterator<Item = (Option<Name>, Mono)> {
        let c = self.cands.get(key);
        let bare = c.is_some_and(|c| c.bare());
        let due = move |n: &Option<Name>| match n {
            None => bare.then_some(Mono(0)),
            Some(n) => {
                let showed = |a| after(self.showed.get(n).and_then(|x| x.get(a)).copied());
                self.lacking.get(n).map_or_else(|| Some(showed(&None)), |l| l.iter().map(showed).min())
            }
        };
        c.into_iter().flat_map(|c| &c.targets).filter(|x| !x.1.quiet && x.1.met.is_none()).filter_map(move |(n, t)| Some((*n, due(n)?.max(after(t.tried)))))
    }

    /// A candidate waits until a name and an address of it are due; one that is up, with nobody to look for or with a dial
    /// at each address, for nothing.
    fn schedule(&mut self, key: Key, now: Mono) {
        let Some(c) = self.cands.get(&key).filter(|c| !c.why.is_empty()) else { return };
        let address = match c.address(now) {
            _ if c.up.is_some() => None,
            Ok(_) => Some(Mono(0)),
            Err(at) => at,
        };
        let name = self.looked_for(&key).map(|x| x.1).min();
        let wait = name.zip(address).map(|(n, a)| if n.max(a) <= now { Wait::Due(c.place()) } else { Wait::At(n.max(a)) });
        if c.wait == wait {
            return;
        }
        self.unwait(&key);
        self.work.touched += 1;
        if let Some(c) = self.cands.get_mut(&key) {
            c.wait = wait;
        }
        match wait {
            Some(Wait::Due(r)) => drop(self.due.insert((r, key))),
            Some(Wait::At(t)) => drop(self.timer.insert((t, key))),
            None => {}
        }
    }

    fn unwait(&mut self, key: &Key) {
        match self.cands.get_mut(key).and_then(|c| c.wait.take()) {
            Some(Wait::Due(r)) => drop(self.due.remove(&(r, *key))),
            Some(Wait::At(t)) => drop(self.timer.remove(&(t, *key))),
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

    /// Where candidate `key` stands (`None`: not a candidate).
    pub fn state(&self, key: &Key) -> Option<State> {
        self.cands.get(key).map(Cand::state)
    }

    /// The connections this node dialed, up or in flight.
    pub fn dialed_conns(&self) -> Vec<ConnId> {
        self.conns.keys().copied().collect()
    }

    /// The address a dialed connection went to (while it is up or in flight).
    pub fn dialed_to(&self, conn: ConnId) -> Option<Address> {
        self.conns.get(&conn).map(|x| x.to.clone())
    }

    /// Tests only: why transport key `key` is dialed, whatever the name.
    #[doc(hidden)]
    pub fn why(&self, key: &Key) -> BTreeSet<Why> {
        self.cands.get(key).into_iter().flat_map(|c| c.why.iter().map(|x| x.0)).collect()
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

/// `of` loses `key` for `name`; whether that was its last.
fn drop_from(of: &mut BTreeMap<Name, BTreeSet<Key>>, name: &Name, key: &Key) -> bool {
    let Some(x) = of.get_mut(name) else { return false };
    x.remove(key);
    if x.is_empty() {
        of.remove(name);
        return true;
    }
    false
}
