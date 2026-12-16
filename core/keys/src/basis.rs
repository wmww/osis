//! Role commits of one thing by what their writers held (spec/commits.md §2 Basis), and which keys count
//! in a reading (spec/keys.md §1; Counts): what keeps the sides of a fork apart.

use osis_base::CommitId;
use std::collections::{BTreeMap, BTreeSet};

/// The held role commits of a thing: the basis each names, and whether it ends anyone (a write taking an
/// actor down, or a close).
#[derive(Clone, Debug, Default)]
pub struct RoleLog {
    commits: BTreeMap<CommitId, (Vec<CommitId>, bool)>,
}

impl RoleLog {
    pub fn add(&mut self, id: CommitId, basis: Vec<CommitId>, ends: bool) {
        self.commits.insert(id, (basis, ends));
    }
    /// Whether a commit naming `basis` has arrived: everything it names is held. Invariant: so a node
    /// holding a key holds every removal its writer held, and boxes nobody at it that the writer knew gone.
    pub fn arrived(&self, basis: &[CommitId]) -> bool {
        basis.iter().all(|c| self.commits.contains_key(c))
    }
    /// The ends a commit rests on: its own and each its basis reaches.
    pub fn ends(&self, id: &CommitId) -> BTreeSet<CommitId> {
        let (mut seen, mut go) = (BTreeSet::new(), vec![*id]);
        while let Some(c) = go.pop() {
            if seen.insert(c) {
                go.extend(self.commits.get(&c).into_iter().flat_map(|x| &x.0));
            }
        }
        seen.retain(|c| self.commits.get(c).is_some_and(|x| x.1));
        seen
    }
    /// Whether what `id` writes of keys counts where `stands` are the ends that stand in the
    /// reading.
    /// Invariant: a key made knowing one side's removal is nothing on the other side; else each side's
    /// rotation is due for the other's for ever.
    pub fn counts(&self, id: &CommitId, stands: impl Fn(&CommitId) -> bool) -> bool {
        self.ends(id).iter().all(stands)
    }
    /// The basis of a commit written now: the commits valid and counting in the writer's reading that no
    /// other such one reaches.
    pub fn newest(&self, valid: impl Fn(&CommitId) -> bool, stands: impl Fn(&CommitId) -> bool) -> Vec<CommitId> {
        let counting: BTreeSet<CommitId> = self.commits.keys().filter(|c| valid(c) && self.counts(c, &stands)).copied().collect();
        let mut named: BTreeSet<CommitId> = BTreeSet::new();
        let mut go: Vec<CommitId> = counting.iter().copied().collect();
        while let Some(c) = go.pop() {
            for b in self.commits.get(&c).into_iter().flat_map(|x| &x.0) {
                if named.insert(*b) {
                    go.push(*b);
                }
            }
        }
        counting.difference(&named).copied().collect()
    }
}

/// Whether a key resting on `earlier` may be carried at one resting on `at` (spec/keys.md §7), `void`
/// the ends that stand on no side of any fork. Invariant: who opens a key was let read by every end it rests
/// on, so a history never hands one side's keys to whom that side removed.
pub fn may_carry(earlier: &BTreeSet<CommitId>, at: &BTreeSet<CommitId>, void: impl Fn(&CommitId) -> bool) -> bool {
    earlier.iter().all(|e| at.contains(e) || void(e))
}
