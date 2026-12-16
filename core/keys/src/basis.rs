//! Role commits of one thing by what their writers held (spec/commits.md §2 Basis), and which keys count
//! in a reading (spec/keys.md §1; Counts): what keeps the sides of a fork apart.

use osis_base::CommitId;
use std::collections::{BTreeMap, BTreeSet};

/// A held role commit of a thing.
#[derive(Clone, Debug)]
struct Said {
    basis: Vec<CommitId>,
    /// What its writer held applied beside its basis (spec/commits.md §2 Held beside).
    beside: Vec<CommitId>,
    /// Whether it ends anyone: a write taking an actor down, or a close.
    ends: bool,
}

/// The held role commits of a thing.
#[derive(Clone, Debug, Default)]
pub struct RoleLog {
    commits: BTreeMap<CommitId, Said>,
}

impl RoleLog {
    pub fn add(&mut self, id: CommitId, basis: Vec<CommitId>, beside: Vec<CommitId>, ends: bool) {
        self.commits.insert(id, Said { basis, beside, ends });
    }
    /// Whether a commit naming `names`, in either list, has arrived: everything it names is held.
    /// Invariant: so a node holding a key holds every removal its writer held, and boxes nobody at it
    /// that the writer knew gone.
    pub fn arrived<'c>(&self, names: impl IntoIterator<Item = &'c CommitId>) -> bool {
        names.into_iter().all(|c| self.commits.contains_key(c))
    }
    /// The ends a commit rests on, its own and each its basis reaches; how many commits its basis
    /// reaches; and whether all of that is held.
    fn reached(&self, id: &CommitId) -> (BTreeSet<CommitId>, u64, bool) {
        let (mut seen, mut ends, mut whole) = (BTreeSet::new(), BTreeSet::new(), true);
        let mut go = vec![*id];
        while let Some(c) = go.pop() {
            if !seen.insert(c) {
                continue;
            }
            match self.commits.get(&c) {
                Some(x) => {
                    go.extend(&x.basis);
                    ends.extend(x.ends.then_some(c));
                }
                None => whole = false,
            }
        }
        (ends, (seen.len() as u64).saturating_sub(1), whole)
    }
    /// The ends a commit rests on: its own and each its basis reaches. `None`: something it reaches is
    /// not held, so there may be more.
    pub fn ends(&self, id: &CommitId) -> Option<BTreeSet<CommitId>> {
        Some(self.reached(id)).filter(|r| r.2).map(|r| r.0)
    }
    /// Whether what `id` writes of keys counts where `stands` are the ends that stand in the
    /// reading. `None`: no held end it rests on falls, and one not held may.
    /// Invariant: a key made knowing one side's removal is nothing on the other side; else each side's
    /// rotation is due for the other's for ever.
    pub fn counts(&self, id: &CommitId, stands: impl Fn(&CommitId) -> bool) -> Option<bool> {
        let (ends, _, whole) = self.reached(id);
        let stand = ends.iter().all(stands);
        (whole || !stand).then_some(stand)
    }
    /// Whether a record numbered `n` in commit `id` may count (spec/keys.md §1): each role commit raises
    /// `n` by one at most. `None`: not by what is held, and not all it reaches is.
    /// Invariant: floors are compared by `n`, so no writer puts one out of reach of later keys.
    pub fn bounds(&self, id: &CommitId, n: u64) -> Option<bool> {
        let (_, below, whole) = self.reached(id);
        let within = n <= below.saturating_add(1);
        (whole || within).then_some(within)
    }
    /// The basis of a commit written now: the commits valid and counting in the writer's reading that no
    /// other such one reaches. `None` where one cannot be told: nothing is written on it.
    pub fn newest(&self, valid: impl Fn(&CommitId) -> bool, stands: impl Fn(&CommitId) -> bool) -> Option<Vec<CommitId>> {
        let mut counting = BTreeSet::new();
        for c in self.commits.keys().filter(|c| valid(c)) {
            if self.counts(c, &stands)? {
                counting.insert(*c);
            }
        }
        let named = self.named(&counting, false);
        Some(counting.difference(&named).copied().collect())
    }
    /// What a commit of basis `basis` written now names beside it (spec/commits.md §2 Held beside), of
    /// the commits `applied` with a grant-class part applied in the writer's reading: those that nothing it
    /// names reaches. Invariant: so whoever holds the commit holds every removal its writer read by,
    /// also one resting on an end that fell there.
    pub fn beside(&self, basis: &[CommitId], applied: impl Fn(&CommitId) -> bool) -> Vec<CommitId> {
        let basis: BTreeSet<CommitId> = basis.iter().copied().collect();
        let from_basis = self.named(&basis, true);
        let left: BTreeSet<CommitId> = self.commits.keys().filter(|c| !basis.contains(c) && !from_basis.contains(c) && applied(c)).copied().collect();
        let named = self.named(&left, true);
        left.difference(&named).copied().collect()
    }
    /// What commits `from` reach by their bases, and by what they hold beside where `both`; none of
    /// `from` but those another reaches.
    fn named(&self, from: &BTreeSet<CommitId>, both: bool) -> BTreeSet<CommitId> {
        let mut named = BTreeSet::new();
        let mut go: Vec<CommitId> = from.iter().copied().collect();
        while let Some(c) = go.pop() {
            let Some(x) = self.commits.get(&c) else { continue };
            for b in x.basis.iter().chain(x.beside.iter().filter(|_| both)) {
                if named.insert(*b) {
                    go.push(*b);
                }
            }
        }
        named
    }
}

/// Whether a key resting on `earlier` may be carried at one resting on `at` (spec/keys.md §7), `void`
/// the ends that stand on no side of any fork. Invariant: who opens a key was let read by every end it rests
/// on, so a history never hands one side's keys to whom that side removed.
pub fn may_carry(earlier: &BTreeSet<CommitId>, at: &BTreeSet<CommitId>, void: impl Fn(&CommitId) -> bool) -> bool {
    earlier.iter().all(|e| at.contains(e) || void(e))
}
