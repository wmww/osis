//! Whom the node dials and when (spec/sync-opens.md §1 Where to dial, Whom to dial, Redial, Dial
//! timeout, One connection per pair).
//!
//! A **candidate** is a dialable key with the reasons it is one (`Why`), each with the address
//! it is known by: the dial peers of a unit it syncs (`Engine::dial_peers`: the nodes the
//! `dial.0` lists of S's things name), redeem's hints (sharer nodes of links and locators
//! being redeemed: `Redemptions::dial_hints`), configured addresses, discovered nodes. Reasons are priorities, never a filter on what opens: they order the dials,
//! nothing else.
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
//! One node may be known by several keys (its dial list's, the one it announces on the LAN), and dial
//! this one too. So a candidate remembers the node thing it last proved, and is not dialed while any
//! connection of that node lasts (`paired`).
//!
//! Work follows change: the due candidates wait in priority order, the waiting ones by time, the
//! quiet ones apart; a step with nothing due touches no candidate. A change moves the quiet
//! candidates only.

use crate::types::{ConnId, FromEngine, OrFail};
use crate::types::Unit;
use osis_base::memo::Effects;
use osis_base::{Mono, Tid};
use osis_engine::Engine;
use osis_blob::Address;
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

/// Where a candidate stands (`Dials::state`; kept as one of the first three).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not connected by a dial of its own.
    Idle,
    Dialing(ConnId),
    Up(ConnId),
    /// Its node is connected by this other connection: not dialed while that lasts.
    Held(ConnId),
}

#[derive(Clone, Debug)]
struct Cand {
    /// Each reason with each address it gives: a dial list is written by many, so one entry hides no other.
    why: BTreeSet<(Why, Address)>,
    /// Its distinct addresses, each with the count of reasons giving it.
    addrs: BTreeMap<Address, usize>,
    state: State,
    /// The node thing it proved on its last connection that kept a record.
    node: Option<Tid>,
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

    /// Where its next dial goes: the address of its best reason, then after each failed dial the
    /// next of its other addresses (at once, `end`), so an address that does not answer (a stale dial
    /// list) never hides one that does (a configured address). O(distinct addresses).
    fn address(&self) -> Option<&Address> {
        let first = &self.why.first()?.1;
        match self.failed % self.addrs.len() {
            0 => Some(first),
            turn => self.addrs.keys().filter(|a| *a != first).nth(turn - 1),
        }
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
    /// S's dial peers now, each with its node thing (empty: S is not synced).
    fn peers(&mut self, s: &Unit) -> Arc<Vec<(Tid, Address)>>;
}

/// The memo effects the product's `Peers` settles: the sync set, and per unit its dial peers.
#[derive(Clone)]
pub struct PeersFx {
    set: crate::set::SyncsFollow,
    peers: Effects<Unit, Arc<Vec<(Tid, Address)>>>,
    /// Redeem's dial hints (`Redemptions::dial_hints`), read again only as they move.
    hints: Effects<(), Arc<Vec<Address>>>,
}

impl Default for PeersFx {
    fn default() -> PeersFx {
        let mut hints = Effects::new("dial hints");
        hints.want(());
        PeersFx { set: crate::set::SyncsFollow::default(), peers: Effects::new("dial peers"), hints }
    }
}

impl PeersFx {
    /// Redeem's dial hints when they moved since the last call (`hints` computes them).
    pub fn hints_moved(&mut self, hints: impl FnOnce() -> Vec<Address>) -> Option<Arc<Vec<Address>>> {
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

fn dial_peers(engine: &mut Engine, store: &crate::store::Store, s: &Unit) -> Arc<Vec<(Tid, Address)>> {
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

    fn peers(&mut self, s: &Unit) -> Arc<Vec<(Tid, Address)>> {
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
    cands: BTreeMap<[u8; 32], Cand>,
    due: BTreeSet<(Place, [u8; 32])>,
    timer: BTreeSet<(Mono, [u8; 32])>,
    /// Connections this node dialed, to their candidate.
    conns: BTreeMap<ConnId, [u8; 32]>,
    in_flight: BTreeSet<ConnId>,
    /// Each node connected, by the connection of it that stays (spec/sync-opens.md §1 One connection per pair).
    pairs: BTreeMap<Tid, ConnId>,
    /// The candidates of each node, by what they proved (`Cand::node`).
    of_node: BTreeMap<Tid, BTreeSet<[u8; 32]>>,
    /// Connections this node dialed whose shared set has a member.
    sharing: BTreeSet<ConnId>,
    /// Quiet candidates: due after the next change.
    quiet: BTreeSet<[u8; 32]>,
    /// Each unit's dial peers as last applied.
    by_sync: BTreeMap<Unit, Arc<Vec<(Tid, Address)>>>,
    configured: Vec<Address>,
    hinted: Vec<Address>,
    discovered: VecDeque<[u8; 32]>,
    next_conn: u64,
    /// This node's own dialable key: never dialed.
    own: Option<[u8; 32]>,
    /// Whom it dials (`Policy::dial`): a candidate it refuses is never offered.
    policy: crate::types::Policy,
    work: Work,
}

impl Dials {
    /// This node's own key, never a candidate, and its policy (`Policy::dial`; a candidate offered
    /// before it changed stays).
    pub fn set_node(&mut self, key: Option<[u8; 32]>, policy: &crate::types::Policy) {
        self.own = key;
        self.policy = policy.clone();
        if let Some(k) = key {
            for (w, a) in self.cands.get(&k).map(|c| c.why.clone()).unwrap_or_default() {
                self.withdraw(w, &a);
            }
        }
    }

    /// `to` is a candidate for `why`; a new candidate or a new address for it is a change for it.
    pub fn offer(&mut self, why: Why, to: Address, now: Mono) {
        if Some(to.key) == self.own || !self.policy.dial(&to) {
            return;
        }
        let key = to.key;
        let c = self.cands.entry(key).or_insert_with(|| Cand { why: BTreeSet::new(), addrs: BTreeMap::new(), state: State::Idle, node: None, last: None, quiet: false, failed: 0, wait: None });
        let before = c.address().cloned();
        // a node is found at one address, the last
        let found = if why == Why::Discovered { c.given(why) } else { Vec::new() };
        for a in found.iter().filter(|a| **a != to) {
            c.remove(why, a);
        }
        if !c.insert(why, to) {
            return;
        }
        let changed = c.address().cloned() != before;
        if why == Why::Discovered && found.is_empty() {
            self.discovered.push_back(key);
            if self.discovered.len() > DISCOVERED_KEEP
                && let Some(old) = self.discovered.pop_front()
            {
                for a in self.cands.get(&old).map(|c| c.given(why)).unwrap_or_default() {
                    self.withdraw(why, &a);
                }
            }
        }
        if changed && let Some(c) = self.cands.get_mut(&key) {
            // an address it was not dialed at: due at once
            c.last = None;
            c.quiet = false;
            self.quiet.remove(&key);
        }
        self.schedule(key, now);
    }

    /// `a` is no longer given by `why`; a candidate with no reason left is forgotten once idle.
    pub fn withdraw(&mut self, why: Why, a: &Address) {
        if self.cands.get_mut(&a.key).is_some_and(|c| c.remove(why, a)) {
            self.withdrawn(&a.key);
        }
    }

    /// A reason of `key` went.
    fn withdrawn(&mut self, key: &[u8; 32]) {
        let Some(c) = self.cands.get_mut(key) else { return };
        self.work.touched += 1;
        if c.why.is_empty() && c.state == State::Idle {
            self.forget(key);
        } else if c.state == State::Idle {
            // its priority may have moved
            self.unwait(key);
            self.schedule(*key, Mono(0));
        }
    }

    /// The configured addresses are now `addrs`.
    pub fn configure(&mut self, addrs: &[Address], now: Mono) {
        if self.configured == addrs {
            return;
        }
        let old = std::mem::replace(&mut self.configured, addrs.to_vec());
        self.readdress(Why::Configured, &old, addrs, now);
    }

    /// Redeem's dial hints are now `addrs`.
    pub fn hint(&mut self, addrs: &[Address], now: Mono) {
        if self.hinted == addrs {
            return;
        }
        let old = std::mem::replace(&mut self.hinted, addrs.to_vec());
        self.readdress(Why::Hint, &old, addrs, now);
    }

    /// Applies the units whose dial peers moved.
    pub fn settle_peers(&mut self, src: &mut impl Peers, now: Mono) {
        for s in src.due() {
            let new = src.peers(&s);
            let old = if new.is_empty() { self.by_sync.remove(&s) } else { self.by_sync.insert(s, new.clone()) }.unwrap_or_default();
            let (old, new): (Vec<Address>, Vec<Address>) = (old.iter().map(|x| x.1.clone()).collect(), new.iter().map(|x| x.1.clone()).collect());
            self.readdress(Why::Sync(s), &old, &new, now);
        }
    }

    /// The addresses for `why` moved from `old` to `new`.
    fn readdress(&mut self, why: Why, old: &[Address], new: &[Address], now: Mono) {
        let (old, new): (BTreeSet<&Address>, BTreeSet<&Address>) = (old.iter().collect(), new.iter().collect());
        // what went goes first, so that an address in its place counts as a new one
        let gone: Vec<&Address> = old.difference(&new).copied().filter(|a| self.cands.get_mut(&a.key).is_some_and(|c| c.remove(why, a))).collect();
        for a in &new {
            self.offer(why, (*a).clone(), now);
        }
        gone.iter().for_each(|a| self.withdrawn(&a.key));
    }

    /// A change this node knows of that could make a peer share something: every quiet
    /// candidate is due again, `REDIAL_MS` after its last dial at the soonest. A link or locator
    /// followed anew (`redeemed`): every quiet and every hinted candidate is due at once, or at once
    /// when its dial or connection of now ends.
    pub fn changed(&mut self, now: Mono, redeemed: bool) {
        let hinted: Vec<[u8; 32]> = if redeemed { self.hinted.iter().map(|a| a.key).collect() } else { Vec::new() };
        for key in std::mem::take(&mut self.quiet).into_iter().chain(hinted) {
            let Some(c) = self.cands.get_mut(&key) else { continue };
            c.quiet = false;
            if redeemed {
                // one dialed or connected already is due at once when that ends: it may fail or be
                // closed for what came before the redemption
                c.last = None;
            }
            self.schedule(key, now);
        }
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

    /// The dials to make now, best first, while fewer than `max_peers` connections share
    /// something or are being dialed: each is numbered here and is `Dialing` until it is up or
    /// ends.
    pub fn dial(&mut self, now: Mono, max_peers: usize) -> Vec<(ConnId, Address)> {
        let mut out = Vec::new();
        while self.room(max_peers) > 0 {
            let Some((_, key)) = self.due.pop_first() else { break };
            let Some(c) = self.cands.get_mut(&key) else { continue };
            let Some(to) = c.address().cloned() else { continue };
            self.next_conn += 1;
            let conn = ConnId(self.next_conn);
            c.wait = None;
            c.state = State::Dialing(conn);
            c.last = Some(now);
            self.conns.insert(conn, key);
            self.in_flight.insert(conn);
            self.work.touched += 1;
            self.work.dials += 1;
            out.push((conn, to));
        }
        out
    }

    /// Dials this node may still make: `max_peers` less the connections it dialed that share something and
    /// the dials in flight (spec/sync-opens.md §1 Whom to dial: never candidates).
    ///
    /// Invariant (security): nobody but this node takes a slot. A stranger shares something for the asking, as a
    /// thing this node wants is named to every peer, so one that dialed in often enough would leave it dialing nobody.
    pub fn room(&self, max_peers: usize) -> usize {
        max_peers.saturating_sub(self.sharing.len() + self.in_flight.len())
    }

    /// A connection this node dialed is up.
    pub fn up(&mut self, conn: ConnId) {
        self.in_flight.remove(&conn);
        if let Some(c) = self.conns.get(&conn).and_then(|k| self.cands.get_mut(k)) {
            c.state = State::Up(conn);
        }
    }

    /// `conn`, whose peer proved `node`, is the one connection of the pair (the pair rule judged): no candidate
    /// of that node is dialed while it lasts.
    pub fn paired(&mut self, conn: ConnId, node: Tid, now: Mono) {
        self.proved(conn, node);
        self.pairs.insert(node, conn);
        self.reschedule(&node, now);
    }

    /// The peer on `conn` proved `node`: known of its candidate from then on, a connection that lost its pair
    /// included.
    pub fn proved(&mut self, conn: ConnId, node: Tid) {
        if let Some(key) = self.conns.get(&conn).copied()
            && let Some(c) = self.cands.get_mut(&key)
            && let old = c.node.replace(node)
            && old != Some(node)
        {
            if let Some(old) = old {
                self.unlist(&old, &key);
            }
            self.of_node.entry(node).or_default().insert(key);
        }
    }

    /// A connection ended (or a dial failed): its candidate is idle again, due by the redial
    /// rule. Where it was the one of its node, so are that node's other candidates.
    pub fn ended(&mut self, conn: ConnId, now: Mono) {
        self.end(conn, false, now);
    }

    /// A connection this node dialed closed sharing nothing (keep or close, spec/sync-opens.md
    /// §1): its candidate is quiet, dialed again after a change.
    pub fn closed_quiet(&mut self, conn: ConnId, now: Mono) {
        self.end(conn, true, now);
    }

    fn end(&mut self, conn: ConnId, quiet: bool, now: Mono) {
        self.in_flight.remove(&conn);
        self.sharing.remove(&conn);
        if let Some(key) = self.conns.remove(&conn)
            && let Some(c) = self.cands.get_mut(&key)
        {
            if c.state == State::Dialing(conn) {
                c.failed = c.failed.wrapping_add(1);
                // the next address of this turn goes at once; the turn's end waits as any
                if c.failed % c.addrs.len().max(1) != 0 {
                    c.last = None;
                }
            }
            c.quiet = quiet;
            c.state = State::Idle;
            if c.why.is_empty() {
                self.forget(&key);
            } else {
                self.schedule(key, now);
            }
        }
        let node = self.pairs.iter().find(|(_, c)| **c == conn).map(|(n, _)| *n);
        if let Some(node) = node {
            self.pairs.remove(&node);
            self.reschedule(&node, now);
        }
    }

    /// The candidates of `node` wait anew: it came to be connected, or is no more.
    fn reschedule(&mut self, node: &Tid, now: Mono) {
        for key in self.of_node.get(node).cloned().unwrap_or_default() {
            self.schedule(key, now);
        }
    }

    /// Candidate `key`, idle with no reason left, goes.
    fn forget(&mut self, key: &[u8; 32]) {
        self.unwait(key);
        self.quiet.remove(key);
        if let Some(node) = self.cands.remove(key).and_then(|c| c.node) {
            self.unlist(&node, key);
        }
    }

    fn unlist(&mut self, node: &Tid, key: &[u8; 32]) {
        if let Some(x) = self.of_node.get_mut(node) {
            x.remove(key);
            if x.is_empty() {
                self.of_node.remove(node);
            }
        }
    }

    /// The connection of candidate `c`'s node, if it is connected.
    fn pair(&self, c: &Cand) -> Option<ConnId> {
        self.pairs.get(&c.node?).copied()
    }

    /// An idle candidate waits for its next dial: a quiet one for a change; else at once if never
    /// dialed, else `REDIAL_MS` after its last dial. One whose node is connected waits for nothing: the
    /// end of that connection schedules it.
    fn schedule(&mut self, key: [u8; 32], now: Mono) {
        let connected = self.cands.get(&key).is_some_and(|c| self.pair(c).is_some());
        let Some(c) = self.cands.get_mut(&key) else { return };
        if c.state != State::Idle {
            return;
        }
        if c.quiet {
            if self.quiet.insert(key) {
                self.work.touched += 1;
            }
            return self.unwait(&key);
        }
        if connected {
            return self.unwait(&key);
        }
        let at = c.last.map_or(Mono(0), |t| t.after(REDIAL_MS));
        let wait = if at <= now { Wait::Due(c.place()) } else { Wait::At(at) };
        if c.wait == Some(wait) {
            return;
        }
        let old = c.wait.replace(wait);
        self.work.touched += 1;
        match old {
            Some(Wait::Due(r)) => {
                self.due.remove(&(r, key));
            }
            Some(Wait::At(t)) => {
                self.timer.remove(&(t, key));
            }
            None => {}
        }
        match wait {
            Wait::Due(r) => self.due.insert((r, key)),
            Wait::At(t) => self.timer.insert((t, key)),
        };
    }

    fn unwait(&mut self, key: &[u8; 32]) {
        let Some(c) = self.cands.get_mut(key) else { return };
        match c.wait.take() {
            Some(Wait::Due(r)) => {
                self.due.remove(&(r, *key));
            }
            Some(Wait::At(t)) => {
                self.timer.remove(&(t, *key));
            }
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
    pub fn state(&self, key: &[u8; 32]) -> Option<State> {
        let c = self.cands.get(key)?;
        Some(match (c.state, self.pair(c)) {
            (State::Idle, Some(w)) => State::Held(w),
            (s, _) => s,
        })
    }

    /// The connections this node dialed, up or in flight.
    pub fn dialed_conns(&self) -> Vec<ConnId> {
        self.conns.keys().copied().collect()
    }

    /// The address a dialed connection went to (while it is up or in flight).
    pub fn dialed_to(&self, conn: ConnId) -> Option<Address> {
        self.conns.get(&conn).and_then(|k| self.cands.get(k)).and_then(|c| c.address()).cloned()
    }

    /// Tests only: why `key` is a candidate.
    #[doc(hidden)]
    pub fn why(&self, key: &[u8; 32]) -> Vec<Why> {
        let mut out: Vec<Why> = self.cands.get(key).into_iter().flat_map(|c| c.why.iter().map(|x| x.0)).collect();
        out.dedup();
        out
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
