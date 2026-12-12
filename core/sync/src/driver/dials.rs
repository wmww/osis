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
//! this node knows of that could make a peer share something (opens' `changed_at` moved, or a link or locator
//! followed anew: `Redemptions::follows`), and
//! still no sooner than `REDIAL_MS` after its last dial, so a stream of changes dials each peer at
//! most once per `REDIAL_MS`. A link or locator followed anew dials at once every hinted and
//! every quiet candidate (`changed`): a redemption is its user's, and waits on whoever may answer
//! it. A new address, or acting for a thing a connection did not prove (`redial_now`), dials at
//! once. Dials go out while fewer than `max_peers` connections share something or are
//! being dialed, by priority, then the longest undialed first (no candidate starves the others of
//! slots). A dialer whose connection lost the pair rule to another connection (`Opens::lost_to`)
//! does not dial that peer while the winner lasts.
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

/// `max_peers` by default (spec/sync-opens.md §1, local policy): connections that share
/// something with this node, or are being dialed, before it dials no more. Resource bound: at 0
/// the node dials nobody (it only serves); at infinity it dials every candidate at once.
pub const MAX_PEERS: usize = 32;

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

/// Where a candidate stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not connected by a dial of its own.
    Idle,
    Dialing(ConnId),
    Up(ConnId),
    /// Its dial lost the pair rule to this connection: not dialed while it lasts.
    Held(ConnId),
}

#[derive(Clone, Debug)]
struct Cand {
    why: BTreeMap<Why, Address>,
    /// Its distinct addresses, each with the count of reasons giving it.
    addrs: BTreeMap<Address, usize>,
    state: State,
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
        self.why.keys().next().map_or(u8::MAX, Why::rank)
    }

    fn place(&self) -> Place {
        (self.rank(), self.last.map_or(0, |t| t.0.saturating_add(1)))
    }

    /// Where its next dial goes: the address of its best reason, then after each failed dial the
    /// next of its other addresses (at once, `end`), so an address that does not answer (a stale dial
    /// list) never hides one that does (a configured address). O(distinct addresses).
    fn address(&self) -> Option<&Address> {
        let first = self.why.values().next()?;
        match self.failed % self.addrs.len() {
            0 => Some(first),
            turn => self.addrs.keys().filter(|a| *a != first).nth(turn - 1),
        }
    }

    /// `why` gives `to`; the address it gave before, if any.
    fn insert(&mut self, why: Why, to: Address) -> Option<Address> {
        *self.addrs.entry(to.clone()).or_default() += 1;
        let old = self.why.insert(why, to);
        if let Some(a) = &old {
            self.unlist(a);
        }
        old
    }

    /// `why` gives nothing; whether it gave an address.
    fn remove(&mut self, why: &Why) -> bool {
        let Some(a) = self.why.remove(why) else { return false };
        self.unlist(&a);
        true
    }

    fn unlist(&mut self, a: &Address) {
        if let Some(n) = self.addrs.get_mut(a) {
            *n -= 1;
            if *n == 0 {
                self.addrs.remove(a);
            }
        }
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
    /// Candidates held by a connection that won their pair.
    held: BTreeMap<ConnId, BTreeSet<[u8; 32]>>,
    /// Connections whose shared set has a member.
    sharing: BTreeSet<ConnId>,
    /// Quiet candidates: due after the next change.
    quiet: BTreeSet<[u8; 32]>,
    /// Each unit's dial peers as last applied.
    by_sync: BTreeMap<Unit, Arc<Vec<(Tid, Address)>>>,
    /// Per node thing, the keys its dial peer entries give, each with the count of units
    /// giving it: whom to dial for a peer proven as that node (`redial_now`).
    nodes: BTreeMap<Tid, BTreeMap<[u8; 32], usize>>,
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
            for w in self.cands.get(&k).map(|c| c.why.keys().copied().collect::<Vec<_>>()).unwrap_or_default() {
                self.withdraw(&w, &k);
            }
        }
    }

    /// `to` is a candidate for `why`; a new candidate or a new address for it is a change for it.
    pub fn offer(&mut self, why: Why, to: Address, now: Mono) {
        if Some(to.key) == self.own || !self.policy.dial(&to) {
            return;
        }
        let key = to.key;
        let c = self.cands.entry(key).or_insert_with(|| Cand { why: BTreeMap::new(), addrs: BTreeMap::new(), state: State::Idle, last: None, quiet: false, failed: 0, wait: None });
        let before = c.address().cloned();
        if c.insert(why, to).is_some() && c.address().cloned() == before {
            return;
        }
        let changed = c.address().cloned() != before;
        if why == Why::Discovered {
            self.discovered.push_back(key);
            if self.discovered.len() > DISCOVERED_KEEP
                && let Some(old) = self.discovered.pop_front()
            {
                self.withdraw(&Why::Discovered, &old);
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

    /// `key` is no longer a candidate for `why`; one with no reason left is forgotten once idle.
    pub fn withdraw(&mut self, why: &Why, key: &[u8; 32]) {
        let Some(c) = self.cands.get_mut(key) else { return };
        if !c.remove(why) {
            return;
        }
        if *why == Why::Discovered
            && let Some(i) = self.discovered.iter().position(|k| k == key)
        {
            self.discovered.remove(i);
        }
        self.work.touched += 1;
        if c.why.is_empty() && c.state == State::Idle {
            self.unwait(key);
            self.quiet.remove(key);
            self.cands.remove(key);
        } else if c.state == State::Idle {
            // its priority may have moved
            self.unwait(key);
            self.schedule(*key, Mono(0));
        }
    }

    /// Every dial peer and hint goes (the modules start again: they are offered afresh).
    pub fn forget_peers(&mut self) {
        self.nodes.clear();
        for (s, addrs) in std::mem::take(&mut self.by_sync) {
            for (_, a) in addrs.iter() {
                self.withdraw(&Why::Sync(s), &a.key);
            }
        }
        for a in std::mem::take(&mut self.hinted) {
            self.withdraw(&Why::Hint, &a.key);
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
            for (n, a) in old.iter() {
                if let Some(keys) = self.nodes.get_mut(n) {
                    if let Some(c) = keys.get_mut(&a.key) {
                        *c -= 1;
                        if *c == 0 {
                            keys.remove(&a.key);
                        }
                    }
                    if keys.is_empty() {
                        self.nodes.remove(n);
                    }
                }
            }
            for (n, a) in new.iter() {
                *self.nodes.entry(*n).or_default().entry(a.key).or_default() += 1;
            }
            let (old, new): (Vec<Address>, Vec<Address>) = (old.iter().map(|x| x.1.clone()).collect(), new.iter().map(|x| x.1.clone()).collect());
            self.readdress(Why::Sync(s), &old, &new, now);
        }
    }

    /// The addresses for `why` moved from `old` to `new`: a key no longer among them is withdrawn,
    /// each of `new` offered.
    fn readdress(&mut self, why: Why, old: &[Address], new: &[Address], now: Mono) {
        for a in old.iter().filter(|a| !new.iter().any(|b| b.key == a.key)) {
            self.withdraw(&why, &a.key);
        }
        for a in new {
            self.offer(why, a.clone(), now);
        }
    }

    /// A change this node knows of that could make a peer share something: every quiet
    /// candidate is due again, `REDIAL_MS` after its last dial at the soonest. A link or locator
    /// followed anew (`redeemed`): every quiet and every idle hinted candidate is due at once.
    pub fn changed(&mut self, now: Mono, redeemed: bool) {
        let hinted: Vec<[u8; 32]> = if redeemed { self.hinted.iter().map(|a| a.key).collect() } else { Vec::new() };
        for key in std::mem::take(&mut self.quiet).into_iter().chain(hinted) {
            let Some(c) = self.cands.get_mut(&key) else { continue };
            c.quiet = false;
            if c.state != State::Idle {
                continue;
            }
            if redeemed {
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

    /// Dials this node may still make: `max_peers` less the connections sharing something and
    /// the dials in flight (spec/sync-opens.md §1 Whom to dial: never candidates).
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

    /// A connection ended (or a dial failed): its candidate is idle again, due by the redial
    /// rule; one whose dial lost its pair to the live connection `lost_to` is held by it. The
    /// candidates it held are idle again.
    pub fn ended(&mut self, conn: ConnId, lost_to: Option<ConnId>, now: Mono) {
        self.end(conn, lost_to, false, now);
    }

    /// A connection this node dialed closed sharing nothing (keep or close, spec/sync-opens.md
    /// §1): its candidate is quiet, dialed again after a change.
    pub fn closed_quiet(&mut self, conn: ConnId, now: Mono) {
        self.end(conn, None, true, now);
    }

    fn end(&mut self, conn: ConnId, lost_to: Option<ConnId>, quiet: bool, now: Mono) {
        self.in_flight.remove(&conn);
        self.sharing.remove(&conn);
        for key in self.held.remove(&conn).unwrap_or_default() {
            self.idle(key, now);
        }
        let Some(key) = self.conns.remove(&conn) else { return };
        match (lost_to, self.cands.get_mut(&key)) {
            (Some(w), Some(c)) => {
                c.state = State::Held(w);
                self.held.entry(w).or_default().insert(key);
            }
            (None, Some(c)) => {
                if c.state == State::Dialing(conn) {
                    c.failed = c.failed.wrapping_add(1);
                    // the next address of this turn goes at once; the turn's end waits as any
                    if c.failed % c.addrs.len().max(1) != 0 {
                        c.last = None;
                    }
                }
                c.quiet = quiet;
                self.idle(key, now);
            }
            _ => {}
        }
    }

    /// The candidates `conn` reaches are due at once, whatever their last dial, once it ends: its
    /// dial's, those held by it, and those the dial lists give for `node`, the node thing its
    /// peer proved. This node closes it for acting for a thing it did not prove there
    /// (spec/sync-opens.md §1), whichever side dialed it.
    pub fn redial_now(&mut self, conn: ConnId, node: Option<Tid>, now: Mono) {
        let by_node = node.and_then(|n| self.nodes.get(&n)).into_iter().flat_map(|k| k.keys());
        let keys: BTreeSet<[u8; 32]> = self.conns.get(&conn).into_iter().chain(self.held.get(&conn).into_iter().flatten()).chain(by_node).copied().collect();
        for key in keys {
            let Some(c) = self.cands.get_mut(&key) else { continue };
            match c.state {
                // one reached another way stays as it is
                State::Up(o) | State::Held(o) | State::Dialing(o) if o != conn => continue,
                _ => {}
            }
            c.last = None;
            c.quiet = false;
            self.quiet.remove(&key);
            self.schedule(key, now);
        }
    }

    fn idle(&mut self, key: [u8; 32], now: Mono) {
        let Some(c) = self.cands.get_mut(&key) else { return };
        c.state = State::Idle;
        if c.why.is_empty() {
            self.cands.remove(&key);
            self.quiet.remove(&key);
            return;
        }
        self.schedule(key, now);
    }

    /// An idle candidate waits for its next dial: a quiet one for a change; else at once if never
    /// dialed, else `REDIAL_MS` after its last dial.
    fn schedule(&mut self, key: [u8; 32], now: Mono) {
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

    /// Whether a connection's shared set has a member (opens' word after each member moved).
    pub fn sharing(&mut self, conn: ConnId, shares: bool) {
        if shares {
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
        self.cands.get(key).map(|c| c.state)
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
        self.cands.get(key).map(|c| c.why.keys().copied().collect()).unwrap_or_default()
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
