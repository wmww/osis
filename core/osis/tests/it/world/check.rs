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
    }

    /// The nodes the log gives read or above on `t`.
    pub fn readers(&self, t: &Tid) -> Vec<usize> {
        self.log.roles.get(t).into_iter().flatten().filter(|(_, r)| **r >= Role::Read).map(|(i, _)| *i).collect()
    }

    /// Promise `convergence`: nodes that exchanged what they hold read alike. Every node the log
    /// gives read on a thing reads each aspect as every other such node does.
    pub fn readers_read_alike(&self) {
        for t in self.log.roles.keys() {
            let readers = self.readers(t);
            for (k, name) in ASPECTS.iter().enumerate() {
                let reads: Vec<(usize, Option<i64>)> = readers.iter().map(|&i| (i, self.read(i, *t, k))).collect();
                assert!(reads.windows(2).all(|p| p[0].1 == p[1].1), "convergence: holders of {t} read {name} unlike: {reads:?}");
            }
        }
    }

    /// Promises `reader-learns-only-what-it-may` and `no-taking-back`: a node never given read on
    /// a thing (none, or sync only: keeping it unread) reads nothing of it; a removed node reads
    /// no value a node holding its removal wrote after it.
    pub fn reads_only_what_it_may(&self) {
        for t in self.log.roles.keys() {
            let (readers, ever) = (self.readers(t), self.log.removed.get(t));
            for i in 0..self.nodes.len() {
                if readers.contains(&i) || ever.is_some_and(|r| r.contains(&i)) {
                    continue;
                }
                for (k, name) in ASPECTS.iter().enumerate() {
                    assert_eq!(self.read(i, *t, k), None, "reader-learns-only-what-it-may: node {i}, never given read on {t}, reads {name}");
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
    pub fn superseded_stays_gone(&self) {
        for (t, k, v) in &self.log.superseded {
            for i in self.readers(t) {
                assert_ne!(self.read(i, *t, *k), Some(*v), "crdt-ops: node {i} reads {} = {v} of {t}, which a later write replaced", ASPECTS[*k]);
            }
        }
    }
}
