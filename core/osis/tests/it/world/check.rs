//! The promises that hold of any history, judged at quiet from the world's log alone, never from
//! what a node answers about itself (notes/test-design.md, The world).

use super::{ASPECTS, World};
use osis::{Role, Tid};

impl World {
    /// Every check below, after `quiet`.
    pub fn check(&self) {
        self.readers_read_alike();
        self.reads_only_what_it_may();
        self.superseded_stays_gone();
        self.standing_writes_arrive();
        self.nothing_pends();
        self.sides_read_alike();
        self.own_writes_at_input_ends();
    }

    /// The nodes the log gives read or above on `t`.
    pub fn readers(&self, t: &Tid) -> Vec<usize> {
        self.log.roles.get(t).into_iter().flatten().filter(|(_, r)| **r >= Role::Read).map(|(i, _)| *i).collect()
    }

    /// The readers of `t` the checks of reaching judge: those holding it reached from its admin
    /// (`reached`), and not pending on a fork there (they read nothing).
    fn judged(&self, t: &Tid) -> Vec<usize> {
        self.readers(t).into_iter().filter(|i| self.reached(t, *i) && !self.pending(*i, *t)).collect()
    }

    /// Promise `convergence`: nodes that exchanged what they hold read alike. Every node the log
    /// gives read on a thing reads each aspect as every other such node does.
    pub fn readers_read_alike(&self) {
        // a forked thing's readers read alike by side (`sides_read_alike`)
        for t in self.log.roles.keys().filter(|t| !self.log.forks.contains_key(t)) {
            let readers = self.judged(t);
            for (k, name) in ASPECTS.iter().enumerate() {
                let reads: Vec<(usize, Option<i64>)> = readers.iter().map(|&i| (i, self.read(i, *t, k))).collect();
                assert!(reads.windows(2).all(|p| p[0].1 == p[1].1), "convergence: holders of {t} read {name} unlike: {reads:?}");
            }
        }
    }

    /// Promises `reader-learns-only-what-it-may` and `no-taking-back`: every value read is one the
    /// world wrote there (values are unique in the world, so none of another thing or aspect); a
    /// node never given read on a thing (none, or sync only: keeping it in a blind store) reads nothing of
    /// it; a removed node reads no value a node holding its removal wrote after it.
    pub fn reads_only_what_it_may(&self) {
        for t in self.log.roles.keys() {
            let (readers, ever) = (self.readers(t), self.log.removed.get(t));
            for i in 0..self.nodes.len() {
                for (k, name) in ASPECTS.iter().enumerate() {
                    let v = self.read(i, *t, k);
                    if let Some(v) = v {
                        assert!(self.log.writes.contains_key(&(*t, k, v)), "reader-learns-only-what-it-may: node {i} reads {name} = {v} of {t}, never written there");
                    }
                    if !readers.contains(&i) && !ever.is_some_and(|r| r.contains(&i)) {
                        assert_eq!(v, None, "reader-learns-only-what-it-may: node {i}, never given read on {t}, reads {name}");
                    }
                }
            }
        }
        for ((t, k, v), gone) in &self.log.after_removal {
            for &i in gone {
                assert_ne!(self.read(i, *t, *k), Some(*v), "no-taking-back: node {i}, removed from {t}, reads {} = {v} written after by node {}", ASPECTS[*k], self.log.writes[&(*t, *k, *v)]);
            }
        }
    }

    /// Promise `crdt-ops` (a register's set replaces what its writer read): a value some node
    /// wrote over or removed after reading it is read by no holder once synced.
    // Of a forked thing neither this nor `standing_writes_arrive` holds: a side drops what the other
    // party wrote that its author had not seen (spec/validity.md §5), a write that stood among them.
    pub fn superseded_stays_gone(&self) {
        for (t, k, v) in self.log.superseded.iter().filter(|x| !self.log.forks.contains_key(&x.0)) {
            for i in self.judged(t) {
                assert_ne!(self.read(i, *t, *k), Some(*v), "crdt-ops: node {i} reads {} = {v} of {t}, which a later write replaced", ASPECTS[*k]);
            }
        }
    }

    /// Promise `common-synced`: an aspect a standing write set and no node cleared is read as some
    /// value by every reader (a write lost everywhere, its writer included, reads alike).
    pub fn standing_writes_arrive(&self) {
        for (t, k) in self.log.stood.difference(&self.log.cleared).filter(|x| !self.log.forks.contains_key(&x.0)) {
            for i in self.judged(t) {
                assert!(self.read(i, *t, *k).is_some(), "common-synced: node {i} reads nothing at {} of {t}, set by a standing write", ASPECTS[*k]);
            }
        }
    }

    /// Promise `forks-permanent` (notes/forks-principle.md, Properties 3 and 4): of a forked
    /// thing, the nodes of one side reached through that side's nodes (`reached_on`), but those
    /// whose grant it dropped (`Log::dropped`), read alike; none of a side, nor one removed there,
    /// reads what a node on the other side wrote there, and one dropped there reads nothing
    /// written there since.
    pub fn sides_read_alike(&self) {
        for (t, sides) in &self.log.sides {
            let (a, b) = self.log.forks[t];
            for side in [a, b] {
                let dropped = self.log.dropped.get(&(*t, side));
                let on: Vec<usize> = sides.iter().filter(|(j, s)| **s == side && !dropped.is_some_and(|d| d.contains(j)) && self.reached_on(t, **j, side)).map(|(j, _)| *j).collect();
                for (k, name) in ASPECTS.iter().enumerate() {
                    let reads: Vec<(usize, Option<i64>)> = on.iter().map(|&i| (i, self.read(i, *t, k))).collect();
                    assert!(reads.windows(2).all(|p| p[0].1 == p[1].1), "forks: side of node {side} on {t} reads {name} unlike: {reads:?}");
                }
            }
            let removed = self.log.side_removed.iter().filter(|((u, j), _)| u == t && !sides.contains_key(j)).map(|((_, j), s)| (j, s));
            for (&i, &side) in sides.iter().chain(removed) {
                for (k, name) in ASPECTS.iter().enumerate() {
                    if let Some(v) = self.read(i, *t, k)
                        && let Some(&w) = self.log.fork_writes.get(&(*t, k, v))
                    {
                        assert_eq!(w, side, "forks: node {i}, on node {side}'s side of {t}, reads {name} = {v}, written on node {w}'s side");
                        let dropped = self.log.dropped.get(&(*t, side)).is_some_and(|d| d.contains(&i));
                        assert!(!dropped, "forks: node {i}, dropped on node {side}'s side of {t}, reads {name} = {v}, written there after the fork");
                    }
                }
            }
        }
    }

    /// spec/commits.md §4 Pending: at quiet a node pends only on a local input not in hand, and
    /// only while carried (`Engine::pends_at_quiet`, shared with the osis-sync harness). The one
    /// epoch it may wait on is one made on the other side of a forked thing (`other_sides`;
    /// excluded, spec/validity.md §5.4).
    pub fn nothing_pends(&self) {
        use osis::internals::engine::Reason;
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(db) = &n.db else { continue };
            let epochs: Vec<_> = osis::internals::with_engine(db, |e| e.pending()).into_iter().filter_map(|(_, r)| if let Reason::Epoch(t, e) = r { Some((t, e)) } else { None }).collect();
            let excluded: std::collections::BTreeSet<_> = epochs.into_iter().filter(|(t, e)| self.other_sides(i, t, e)).collect();
            let stuck = osis::internals::with_engine(db, |e| e.pends_at_quiet(|t, x| excluded.contains(&(*t, *x)))).unwrap();
            assert!(stuck.is_empty(), "node {i} pends at quiet: {stuck:?}");
        }
    }

    /// spec/validity.md §5.2 No order, no side: a node writes nothing of its own partway through
    /// an input, a delivery above all (`Engine::own_written_partway`, since its last open).
    pub fn own_writes_at_input_ends(&self) {
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(db) = &n.db else { continue };
            let n = osis::internals::with_engine(db, |e| e.own_written_partway());
            assert_eq!(n, 0, "node {i} wrote {n} own commits partway through an input");
        }
    }

    /// Whether read epoch `e` of forked thing `t` was made on the other side from node `i`'s:
    /// its rotator, as any node holding it valid records, stood on the other side when it
    /// rotated it (`Log::rotated_on`, else where it stands now); none held at the fork was. A node
    /// lowered or removed on its side since (`Log::side_removed`) stands on that side still: it
    /// takes no side's role change after, and rotates nothing there. The
    /// one epoch a write may wait on at quiet (spec/keys.md §9 Taken in for writes): its side takes in nothing made knowing
    /// the lowering it defeats (spec/validity.md §5.4, the node's own writes included), nor a
    /// rotation by the party it removed.
    fn other_sides(&self, i: usize, t: &Tid, e: &osis::internals::crypto::Epoch) -> bool {
        let Some(sides) = self.log.sides.get(t) else { return false };
        let stood = |j: usize| sides.get(&j).or_else(|| self.log.side_removed.get(&(*t, j)));
        let Some(mine) = stood(i) else { return false };
        match self.log.rotated_on.get(&(*t, *e)) {
            Some(None) => return false,
            Some(Some(side)) => return side != mine,
            None => {}
        }
        let authors: std::collections::BTreeSet<Tid> = self
            .nodes
            .iter()
            .filter_map(|n| n.db.as_ref())
            .flat_map(|db| osis::internals::with_engine(db, |x| x.epochs(t).and_then(|v| v.read.get(e).map(|info| info.rotations.keys().filter_map(|c| x.header(c).map(|h| h.author)).collect::<Vec<_>>())).unwrap_or_default()))
            .collect();
        (0..self.nodes.len()).any(|j| authors.contains(&self.party(j)) && stood(j).is_some_and(|s| s != mine))
    }
}
