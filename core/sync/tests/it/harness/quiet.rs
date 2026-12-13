//! The must-hold checks at quiet (`World::run`): each node logs its must-hold bodies
//! (`unlogged_must_holds`) and every caught-up reader holds them (`unreached_must_holds`). They
//! judge only the units that moved since they last ran (`Moved`), so a run costs what it changed;
//! the whole world where the world itself moved (a node added, opened again or online again, a
//! liar, a node's dial publishing or fork side) and once more at the test's end (`World`'s drop).

use super::World;
use osis_base::memo::{Feed, Removals};
use osis_base::{BlobId, CommitId, Tid};
use osis_blob::Unit;
use osis_engine::sync::BodyId;
use osis_sync::ConnId;
use std::collections::{BTreeMap, BTreeSet};

/// What the must-hold checks judge: every unit, or those named.
pub(super) enum Scope {
    Whole,
    Units(BTreeSet<Unit>),
}

impl Scope {
    fn has(&self, s: &Unit) -> bool {
        match self {
            Scope::Whole => true,
            Scope::Units(u) => u.contains(s),
        }
    }
}

/// What moved since the must-hold checks last ran: per node, cursors over what its store and
/// engine change (entries, holdings, commits held or opened); the units and commits they named
/// so far; and the world as the checks last saw it, for what no cursor follows (read's verdicts,
/// pending commits, sources and members per unit, the secrets opening each unit read, compared
/// whole: memory only). A unit moved where an
/// input of either check under it did at some node; a commit moved names the units of its bodies.
#[derive(Default)]
pub(super) struct Moved {
    /// Per node; none (or missing): the node is new or opened again since, so the next check is
    /// whole.
    feeds: Vec<Option<Feeds>>,
    units: BTreeSet<Unit>,
    commits: BTreeSet<CommitId>,
    seen: Option<Seen>,
    /// `World::deliveries` at the last run's checks: the world is still at that quiet while
    /// equal (the end's whole check runs only then).
    pub quiet_at: Option<u64>,
    /// Whether the last check was whole (the end's is then due nothing).
    whole: bool,
}

struct Feeds {
    entries: Feed<(Unit, BlobId)>,
    syncs: Feed<Unit>,
    commits: Feed<CommitId>,
    unheld: Removals<CommitId>,
    blobs: Feed<BlobId>,
}

/// The world as the checks last saw it.
#[derive(PartialEq)]
struct Seen {
    online: Vec<bool>,
    liars: BTreeSet<usize>,
    nodes: Vec<NodeSeen>,
}

#[derive(PartialEq)]
struct NodeSeen {
    dials: bool,
    side: BTreeSet<(CommitId, u32, osis_base::Holder)>,
    musts: BTreeSet<(Unit, BodyId)>,
    /// What it holds pending, and why.
    pending: BTreeMap<CommitId, osis_engine::Reason>,
    /// Per unit it reads, the secrets opening its thing's wraps (moved by commits under other
    /// units too: a box opened by a secret its account gained).
    secrets: BTreeMap<Unit, Vec<osis_crypto::Secret32>>,
    /// Per unit: each source's connection, peer and whether caught up; each open member.
    units: BTreeMap<Unit, UnitSeen>,
}

/// A unit's sources at a node (connection, peer, caught up) and its open members.
type UnitSeen = (BTreeSet<(ConnId, Option<usize>, bool)>, Vec<(ConnId, osis_sync::opens::Member)>);

impl NodeSeen {
    /// The units whose musts, sources or members differ from `other`'s.
    fn moved(&self, other: &NodeSeen, out: &mut BTreeSet<Unit>) {
        out.extend(self.musts.symmetric_difference(&other.musts).map(|(s, _)| *s));
        for (s, x) in &self.units {
            if other.units.get(s) != Some(x) {
                out.insert(*s);
            }
        }
        out.extend(other.units.keys().filter(|s| !self.units.contains_key(*s)));
        out.extend(self.secrets.iter().filter(|(s, x)| other.secrets.get(*s) != Some(*x)).map(|(s, _)| *s));
        out.extend(other.secrets.keys().filter(|s| !self.secrets.contains_key(*s)));
    }
}

impl World {
    /// The must-hold checks over what moved since they last ran (`Moved`).
    pub(super) fn must_holds_moved(&mut self) {
        self.drain_moved();
        let seen = self.seen_now();
        let mut m = std::mem::take(&mut self.moved);
        let whole = m.feeds.len() != self.nodes.len() || m.feeds.iter().any(Option::is_none) || m.seen.as_ref().is_none_or(|x| x.online != seen.online || x.liars != seen.liars || x.nodes.len() != seen.nodes.len() || x.nodes.iter().zip(&seen.nodes).any(|(a, b)| a.dials != b.dials || a.side != b.side));
        let scope = if whole {
            Scope::Whole
        } else {
            let mut units = std::mem::take(&mut m.units);
            for (a, b) in m.seen.iter().flat_map(|x| x.nodes.iter()).zip(&seen.nodes) {
                a.moved(b, &mut units);
            }
            // a commit moved (held, opened, pending or why): the units of its bodies wherever
            // held, and of every must-hold body of it (one a node no longer holds)
            for (a, b) in m.seen.iter().flat_map(|x| x.nodes.iter()).zip(&seen.nodes) {
                m.commits.extend(a.pending.iter().filter(|(c, r)| b.pending.get(*c) != Some(*r)).map(|(c, _)| *c));
                m.commits.extend(b.pending.keys().filter(|c| !a.pending.contains_key(*c)));
            }
            for (i, n) in seen.nodes.iter().enumerate() {
                units.extend(n.musts.iter().filter(|(_, id)| m.commits.contains(&id.commit)).map(|(s, _)| *s));
                for c in &m.commits {
                    if self.engine(i).holds_commit(c) {
                        units.extend(self.engine(i).sync_bodies(c).unwrap().keys().map(|(s, _)| *s));
                    }
                }
            }
            Scope::Units(units)
        };
        m.units.clear();
        m.commits.clear();
        m.seen = Some(seen);
        m.feeds.resize_with(self.nodes.len(), || None);
        self.moved = m;
        for i in 0..self.nodes.len() {
            if self.moved.feeds[i].is_none() {
                let f = self.feeds(i);
                self.moved.feeds[i] = Some(f);
            }
        }
        self.unlogged_must_holds(&scope);
        self.unreached_must_holds(&scope);
        self.moved.quiet_at = Some(self.deliveries);
        self.moved.whole = matches!(scope, Scope::Whole);
    }

    /// The must-hold checks over the whole world, at the test's end, while it stands at its last
    /// run's quiet (no delivery since, nothing in flight, no node opened again, online or offline).
    pub(super) fn must_holds_at_end(&mut self) {
        let still = !self.moved.whole && self.moved.quiet_at == Some(self.deliveries) && self.net.queue.is_empty() && self.moved.feeds.len() == self.nodes.len() && self.moved.feeds.iter().all(Option::is_some) && self.moved.seen.as_ref().is_some_and(|x| x.online == (0..self.nodes.len()).map(|i| self.online(i)).collect::<Vec<_>>());
        if still {
            self.unlogged_must_holds(&Scope::Whole);
            self.unreached_must_holds(&Scope::Whole);
        }
    }

    /// Node `i` opened again (or replaced): the next check is whole.
    pub(super) fn reopened(&mut self, i: usize) {
        if let Some(f) = self.moved.feeds.get_mut(i) {
            *f = None;
        }
    }

    /// Takes what each node's cursors gathered into `moved`.
    pub(super) fn drain_moved(&mut self) {
        let mut feeds = std::mem::take(&mut self.moved.feeds);
        for (i, f) in feeds.iter_mut().enumerate() {
            let Some(f) = f else { continue };
            let m = &mut self.moved;
            m.units.extend(f.entries.added().into_iter().map(|(s, _)| s));
            m.units.extend(f.syncs.added());
            m.commits.extend(f.commits.added());
            m.commits.extend(f.unheld.removed());
            let blobs = f.blobs.added();
            let e = self.engine(i);
            let cs: Vec<CommitId> = blobs.iter().filter_map(|b| e.blob_commit(b)).collect();
            self.moved.commits.extend(cs);
        }
        self.moved.feeds = feeds;
    }

    /// The moved state a copy of this world starts with: what this one's cursors gathered and
    /// the world as its checks last saw it, with cursors over the copy's own nodes.
    pub(super) fn moved_for_copy(&mut self, copy: &mut World) {
        self.drain_moved();
        let m = &self.moved;
        copy.moved = Moved { feeds: Vec::new(), units: m.units.clone(), commits: m.commits.clone(), seen: m.seen.as_ref().map(Seen::clone_seen), quiet_at: None, whole: false };
        copy.moved.feeds = m.feeds.iter().enumerate().map(|(i, f)| f.as_ref().map(|_| copy.feeds(i))).collect();
    }

    fn feeds(&mut self, i: usize) -> Feeds {
        let (entries, syncs) = (self.store(i).entry_feed(), self.store(i).syncs_feed());
        let e = self.engine(i);
        Feeds { entries, syncs, commits: e.commit_feed(), unheld: e.unheld_feed(), blobs: e.blob_feed() }
    }

    fn seen_now(&mut self) -> Seen {
        let online: Vec<bool> = (0..self.nodes.len()).map(|i| self.online(i)).collect();
        let nodes = (0..self.nodes.len()).map(|i| self.node_seen(i, online[i])).collect();
        Seen { online, liars: self.liars.keys().copied().collect(), nodes }
    }

    fn node_seen(&mut self, i: usize, online: bool) -> NodeSeen {
        let peers: BTreeMap<ConnId, usize> = self.links_of(i).into_iter().collect();
        let dials = self.engine(i).publishes_dial().unwrap();
        let side = if online { crate::forks::trust_set(self.engine(i)) } else { BTreeSet::new() };
        let n = &self.node(i).node;
        let musts = n.read().must_bodies().into_iter().collect();
        let mut units: BTreeMap<Unit, UnitSeen> = BTreeMap::new();
        for (s, st) in n.status() {
            units.entry(s).or_default().0.extend(st.sources.iter().map(|(c, x)| (*c, peers.get(c).copied(), x.caught_up)));
        }
        for c in peers.keys() {
            for (s, m) in n.opens().members(*c) {
                units.entry(*s).or_default().1.push((*c, m.clone()));
            }
        }
        let pending = self.engine(i).pending().into_iter().collect();
        let read: Vec<Unit> = self.store(i).syncs().into_iter().filter(|(_, h)| *h == osis_engine::sync::Holding::Read).map(|(s, _)| s).collect();
        let secrets = read.into_iter().map(|s| (s, self.engine(i).opening_secrets_of(&s.tid))).collect();
        NodeSeen { dials, side, musts, pending, units, secrets }
    }

    /// At quiet, each node logs every body it judges must-hold under S, wherever a reader can
    /// pull S from it and the body counts as held (spec/sync-judgement.md §3: must-hold only what
    /// it may log under S; §4 Own store).
    fn unlogged_must_holds(&mut self, scope: &Scope) {
        let mut stuck = Vec::new();
        for i in 0..self.nodes.len() {
            let dials = self.engine(i).publishes_dial().unwrap();
            for (s, id) in self.musts(i, scope) {
                if !dials && self.node(i).node.status_of(&s).is_none_or(|x| x.sources.is_empty()) {
                    continue;
                }
                if self.engine(i).read_facts(&s, &id).unwrap().missing {
                    continue;
                }
                // an entry of a blob of it (the store's lookup before the body's)
                let blobs = self.engine(i).commit_blobs(&id.commit).unwrap();
                if !blobs.iter().any(|b| self.store(i).entry(&s, b).unwrap().is_some() && self.engine(i).blob_body(&s, b).unwrap() == Some(id)) {
                    stuck.push((i, s, id));
                }
            }
        }
        let statuses: BTreeSet<String> = stuck.iter().map(|(i, s, _)| format!("\n  node {i} {s:?}: {:?}", self.node(*i).node.status_of(s))).collect();
        assert!(stuck.is_empty(), "must-hold bodies with no entry at quiet (node, S, commit): {stuck:?}\nS's status there:{}", statuses.into_iter().collect::<String>());
    }

    /// The bodies of commits node `i` holds that its read judges must-hold, under the units of
    /// `scope` (each a body `Engine::sync_bodies` names): read's verdicts, not every held
    /// commit's bodies.
    fn musts(&mut self, i: usize, scope: &Scope) -> Vec<(Unit, BodyId)> {
        let musts = self.node(i).node.read().must_bodies();
        let e = self.engine(i);
        musts.into_iter().filter(|(x, id)| scope.has(x) && e.holds_commit(&id.commit) && e.sync_bodies(&id.commit).unwrap().contains_key(&(*x, id.on))).collect()
    }

    /// The commits node `i`'s certificates of things `ts` name (`Engine::certificates`: copies,
    /// headers, mintings).
    fn certified(&mut self, i: usize, ts: &BTreeSet<Tid>) -> BTreeSet<CommitId> {
        let mut out = BTreeSet::new();
        for t in ts {
            let c = self.engine(i).certificates(&Unit::thing(*t)).unwrap();
            out.extend(c.commits.keys().chain(c.headers.iter()).chain(c.mintings.keys()).copied());
        }
        out
    }

    /// The blobs of body `id` under `s` as node `i` opened or sealed them (`Engine::blob_body`).
    fn body_blobs(&mut self, i: usize, s: &Unit, id: &BodyId) -> Vec<BlobId> {
        let blobs = self.engine(i).commit_blobs(&id.commit).unwrap();
        blobs.iter().copied().filter(|b| self.engine(i).blob_body(s, b).unwrap() == Some(*id)).collect()
    }

    /// At quiet, a body some node judges must-hold under S (so may log, and logs) reaches every
    /// reader of S connected to it, caught up on S there and able to open that node's entry of
    /// it (spec/sync-judgement.md §3 Loggable is no way to lose a body a reader needs: who may
    /// log it does). Not while a node lies (it may withhold). A certificate S carries at the
    /// holder (its things' certificates name the commit) is owed only to a reader whose own
    /// certificates of S name it. A reader the holder serves S outdated is owed only that
    /// service, and of it no body the reader deleted (spec/sync-opens.md §6 Service: the
    /// superseding entries of the epochs it proved and the entries carrying its claims; the
    /// holder is served no deletion): a store under a fork serves outdated a side that removed
    /// it. That holds only where their heads share no sync epoch, judged from what each holds at
    /// quiet, not from the holder's member: a reader sharing one proves it and is owed whole.
    /// Only between nodes on one side (`forks::trust_set`): another side's writes are no
    /// reader's to hold (spec/validity.md §5.2 Another side's writes).
    fn unreached_must_holds(&mut self, scope: &Scope) {
        if !self.liars.is_empty() {
            return;
        }
        let mut lost = Vec::new();
        let on: Vec<usize> = (0..self.nodes.len()).filter(|j| self.online(*j)).collect();
        let sides: BTreeMap<usize, _> = on.iter().map(|&i| (i, crate::forks::trust_set(self.engine(i)))).collect();
        // per holder, its must-hold bodies by unit and the commits its certificates of each name
        let mut musts: BTreeMap<usize, BTreeMap<Unit, Vec<BodyId>>> = BTreeMap::new();
        let mut certified: BTreeMap<(usize, Unit), BTreeSet<CommitId>> = BTreeMap::new();
        for &j in &on {
            let peers: BTreeMap<ConnId, usize> = self.links_of(j).into_iter().collect();
            for (s, h) in self.store(j).syncs() {
                if h != osis_engine::sync::Holding::Read || !scope.has(&s) {
                    continue;
                }
                let Some(st) = self.node(j).node.status_of(&s) else { continue };
                let holders: Vec<(usize, ConnId)> = st.sources.iter().filter(|(_, x)| x.caught_up).filter_map(|(c, _)| Some((*peers.get(c)?, *c))).filter(|(i, _)| on.contains(i)).collect();
                let t: BTreeSet<Tid> = [s.tid].into();
                let secrets: Vec<_> = t.iter().flat_map(|t| self.engine(j).opening_secrets_of(t)).flat_map(|x| [x.clone(), osis_crypto::roles_secret(&x)]).collect();
                let certified_at_j = self.certified(j, &t);
                let head_keys = |w: &mut Self, n: usize| -> BTreeSet<[u8; 32]> { w.engine(n).unit_head(&s.tid).unwrap().into_iter().flat_map(|o| o.head.sync.iter().filter_map(|h| h.sync.map(|k| k.to_bytes())).collect::<Vec<_>>()).collect() };
                let head_j = head_keys(self, j);
                for (i, c) in holders {
                    if sides.get(&i) != sides.get(&j) {
                        continue;
                    }
                    // what i serves j outdated, as i's member of the connection's other end
                    let Some(&(_, back)) = self.net.links.get(&(j, c)) else { continue };
                    let outdated = self.node(i).node.opens().member(back, &s).and_then(|m| m.outdated.clone()).filter(|_| head_j.is_disjoint(&head_keys(self, i)));
                    if let std::collections::btree_map::Entry::Vacant(v) = certified.entry((i, s)) {
                        let held_at_i: BTreeSet<Tid> = self.store(i).syncs().contains_key(&s).then_some(s.tid).into_iter().collect();
                        v.insert(self.certified(i, &held_at_i));
                    }
                    if let std::collections::btree_map::Entry::Vacant(v) = musts.entry(i) {
                        let by = v.insert(BTreeMap::new());
                        for (x, id) in self.musts(i, scope) {
                            by.entry(x).or_default().push(id);
                        }
                    }
                    let certified_at_i = &certified[&(i, s)];
                    for c in musts[&i].get(&s).cloned().unwrap_or_default() {
                        if certified_at_i.contains(&c.commit) && !certified_at_j.contains(&c.commit) {
                            continue;
                        }
                        let blobs = self.body_blobs(i, &s, &c);
                        // needed: j opens the wrap of an entry of it at i (one under an epoch j
                        // never held, say before a grant without history, is not j's to read)
                        let opens = blobs.iter().any(|b| self.store(i).entry(&s, b).unwrap().is_some_and(|e| osis_blob::unwrap_any(secrets.iter(), b, &e.wrap).is_some()));
                        if !opens {
                            continue;
                        }
                        if let Some(o) = &outdated {
                            let deleted = blobs.iter().any(|b| self.store(j).tombstone(&s, b).unwrap().is_some());
                            let served = blobs.iter().any(|b| o.at.iter().any(|(r, e)| self.engine(i).supersedes_epoch(&s, *r, e, b).unwrap()) || o.claims.iter().any(|k| self.store(i).carries_claim(&s, b, k).unwrap()));
                            if deleted || !served {
                                continue;
                            }
                        }
                        // held with no part of its body under S missing, held with its entry
                        // and waiting for its epoch (excluded on j's side, spec/validity.md
                        // §5.4), an entry of it fetched that waits to open (parked), or pending
                        // on what no delivery brings: the clock, or a fault of j's own (its
                        // entry may have left after a pass, the copy carried by a source's
                        // showing: spec/commits.md §4 Pending storage). Pending on anything
                        // else, entry or not, it never applies at quiet (Unjudged.tla `Agree`).
                        let entry = |w: &mut Self| blobs.iter().any(|b| w.store(j).entry(&s, b).unwrap().is_some());
                        let why = self.engine(j).pending().into_iter().find(|(x, _)| *x == c.commit).map(|(_, why)| why);
                        let reached = if self.engine(j).holds_commit(&c.commit) {
                            !self.engine(j).read_facts(&s, &c).unwrap().missing || matches!(why, Some(osis_engine::Reason::Epoch(..))) && entry(self)
                        } else {
                            use osis_engine::Reason;
                            match why {
                                Some(Reason::Drift | Reason::Fault) => true,
                                None | Some(Reason::Parked) => entry(self),
                                Some(_) => false,
                            }
                        };
                        if !reached {
                            lost.push((i, j, s, c));
                        }
                    }
                }
            }
        }
        let first = lost.first().map(|&(i, j, s, c)| self.lost_body(i, j, &s, &c)).unwrap_or_default();
        assert!(lost.is_empty(), "must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): {lost:?}\nthe first: {first}");
    }
}

impl Seen {
    fn clone_seen(&self) -> Seen {
        Seen { online: self.online.clone(), liars: self.liars.clone(), nodes: self.nodes.iter().map(|n| NodeSeen { dials: n.dials, side: n.side.clone(), musts: n.musts.clone(), pending: n.pending.clone(), units: n.units.clone(), secrets: n.secrets.clone() }).collect() }
    }
}
