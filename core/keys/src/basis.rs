//! Role commits of one thing by what their writers held (spec/commits.md §2 Basis), and which keys count
//! in a reading (spec/keys.md §1; Counts): what keeps the sides of a fork apart.

use osis_base::{CommitId, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// A held role commit of a thing.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Said {
    basis: Vec<CommitId>,
    /// What its writer held applied beside its basis (spec/commits.md §2 Held beside).
    beside: Vec<CommitId>,
    /// Whether its header names an end.
    ends: bool,
    frozen: bool,
}

/// The held role commits of a thing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoleLog {
    commits: BTreeMap<CommitId, Said>,
}

/// Whether a key counts in a reading (spec/keys.md §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counts {
    Yes,
    No,
    /// What it rests on cannot be judged yet: it neither counts nor fails.
    Frozen,
}

impl RoleLog {
    pub fn add(&mut self, id: CommitId, basis: Vec<CommitId>, beside: Vec<CommitId>, ends: bool) {
        self.commits.insert(id, Said { basis, beside, ends, frozen: false });
    }
    /// Held commit `id` is undecided (spec/commits.md §4).
    pub fn freeze(&mut self, id: &CommitId) {
        if let Some(c) = self.commits.get_mut(id) {
            c.frozen = true;
        }
    }
    /// The ends a commit rests on, its own and each its basis reaches, and how many commits its basis
    /// reaches. `None`: one of them is not held or is undecided.
    fn reached(&self, id: &CommitId) -> Option<(BTreeSet<CommitId>, u64)> {
        let (mut seen, mut ends) = (BTreeSet::new(), BTreeSet::new());
        let mut go = vec![*id];
        while let Some(c) = go.pop() {
            if seen.insert(c) {
                let x = self.commits.get(&c).filter(|x| !x.frozen)?;
                go.extend(&x.basis);
                ends.extend(x.ends.then_some(c));
            }
        }
        Some((ends, (seen.len() as u64).saturating_sub(1)))
    }
    /// The ends a commit rests on: its own and each its basis reaches. `None`: it is frozen.
    pub fn ends(&self, id: &CommitId) -> Option<BTreeSet<CommitId>> {
        Some(self.reached(id)?.0)
    }
    /// Whether what `id` writes of keys counts where `stands` are the ends that stand in the reading.
    /// Invariant: a key made knowing one side's removal is nothing on the other side; else each side's
    /// rotation is due for the other's for ever.
    /// Invariant: a key resting on what cannot be judged is used for nothing and handed to nobody, so who
    /// holds evidence back gains no key by it and stops no writer.
    pub fn counts(&self, id: &CommitId, stands: impl Fn(&CommitId) -> bool) -> Counts {
        match self.ends(id) {
            None => Counts::Frozen,
            Some(e) if e.iter().all(stands) => Counts::Yes,
            Some(_) => Counts::No,
        }
    }
    /// Whether a record numbered `n` in commit `id` may count (spec/keys.md §1): each role commit raises
    /// `n` by one at most.
    /// Invariant: floors are compared by `n`, so no writer puts one out of reach of later keys.
    pub fn bounds(&self, id: &CommitId, n: u64) -> bool {
        self.reached(id).is_some_and(|(_, below)| n <= below.saturating_add(1))
    }
    /// The basis of a commit written now: the commits valid and counting in the writer's reading that no
    /// other such one reaches.
    pub fn newest(&self, valid: impl Fn(&CommitId) -> bool, stands: impl Fn(&CommitId) -> bool) -> Vec<CommitId> {
        let counting: BTreeSet<CommitId> = self.commits.keys().filter(|c| valid(c) && self.counts(c, &stands) == Counts::Yes).copied().collect();
        counting.difference(&self.named(&counting, false)).copied().collect()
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

/// What says whom a key was kept from (spec/keys.md §7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ground {
    /// An end it rests on.
    End(CommitId),
    /// An actor it marks closed: a close may stand on one side of a fork alone, and is no end of this thing.
    Closed(Tid),
}

/// Whether a key resting on `earlier` may be carried at one resting on `at` (spec/keys.md §7), `void`
/// the ends that stand on no side of any fork. Invariant: who opens a key was let read by every end it rests
/// on, so a history never hands one side's keys to whom that side removed.
pub fn may_carry<G: Ord>(earlier: &BTreeSet<G>, at: &BTreeSet<G>, void: impl Fn(&G) -> bool) -> bool {
    earlier.iter().all(|e| at.contains(e) || void(e))
}
