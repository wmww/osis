//! What of the running transaction's changes the held writes and the history rows have yet to
//! follow (`Dating`): noted by the joins, rebuilds and drops, read by `bounds::settle_index` and
//! `leaving::date_due`.

use imbl::{OrdMap, OrdSet, Vector};
use osis_base::{Ak, CommitId, Tid};
use std::collections::BTreeSet;

type On = (Tid, Ak);

/// The module doc.
#[derive(Clone, Default)]
pub(crate) struct Dating {
    /// Dated aspects whose every part's replaced-at may have moved, dated whole at the
    /// transaction's end.
    whole: OrdSet<On>,
    /// Every aspect ever in `whole` in this transaction.
    rebuilt: OrdSet<On>,
    /// The bodies whose replaced-at the held writes' changes may have moved.
    moved: OrdSet<(On, CommitId)>,
    /// The parts whose leftover was written or removed: a body whose bytes may have changed
    /// under an unchanged form.
    rewritten: Vector<(On, CommitId)>,
    /// The dated aspects on which a join superseded a write: an aspect keeps held writes from
    /// its first death.
    died: OrdSet<On>,
    /// How many notes `rebuilt` and `died` took, repeated ones too.
    notes: u64,
    /// How many settles of held writes revived a write (`osis_crdt::Held::take_revived`): a caller
    /// compares it before and after a change (an expiry stripping the state in place).
    pub(super) revivals: u64,
    /// Per aspect, how far its held writes followed.
    settled: OrdMap<On, At>,
}

/// How far into a transaction's changes the held writes of an aspect are.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct At {
    /// The length of the commits log (`Commits::changes_len`).
    pub(super) log: usize,
    rewritten: usize,
    notes: u64,
}

impl Dating {
    /// Whether anything was noted since `m` (a read settles: that notes nothing).
    #[cfg(debug_assertions)]
    pub(crate) fn moved_since(&self, m: &Dating) -> bool {
        self.notes != m.notes || self.rewritten.len() != m.rewritten.len() || self.moved != m.moved || self.whole != m.whole
    }

    /// The state of `k` was rebuilt, or it turned dated: every part is dated again. Nothing for a signal: its
    /// fires have no rows, each in place by its own `ts` (`leaving::places`).
    pub(super) fn rebuild(&mut self, k: On) {
        if k.1.signal() {
            return;
        }
        self.notes += 1;
        self.rebuilt.insert(k.clone());
        self.whole.insert(k);
    }
    /// A join on `k` superseded a write.
    pub(super) fn death(&mut self, k: On) {
        self.notes += 1;
        self.died.insert(k);
    }
    /// The leftover of `c`'s part on `k` was written or removed.
    pub(super) fn rewrote(&mut self, k: On, c: CommitId) {
        self.rewritten.push_back((k, c));
    }
    /// The held writes of `k` moved the dates of `cs`.
    pub(super) fn moved(&mut self, k: &On, cs: impl IntoIterator<Item = CommitId>) {
        self.moved.extend(cs.into_iter().map(|c| (k.clone(), c)));
    }

    /// Where this transaction's changes stand, its commits log at `log`.
    pub(super) fn at(&self, log: usize) -> At {
        At { log, rewritten: self.rewritten.len(), notes: self.notes }
    }
    /// How far the held writes of `k` followed, if they did.
    pub(super) fn settled(&self, k: &On) -> Option<At> {
        self.settled.get(k).copied()
    }
    pub(super) fn settle(&mut self, k: On, at: At) {
        self.settled.insert(k, at);
    }
    /// `k` keeps no held writes any more.
    pub(super) fn unsettle(&mut self, k: &On) {
        self.settled.remove(k);
    }

    /// Whether the held writes of `k`, if none are kept, may hold a dead one: a join killed one, or
    /// its state was rebuilt.
    pub(super) fn may_be_dead(&self, k: &On) -> bool {
        self.died.contains(k) || self.rebuilt.contains(k)
    }
    /// The bodies on `k` rewritten since `at`.
    pub(super) fn rewritten_since(&self, k: &On, at: At) -> BTreeSet<CommitId> {
        self.rewritten.iter().skip(at.rewritten).filter(|x| x.0 == *k).map(|x| x.1).collect()
    }
    /// Every aspect noted but by `moved`.
    pub(super) fn aspects(&self) -> impl Iterator<Item = &On> {
        self.rewritten.iter().map(|x| &x.0).chain(&self.died).chain(&self.rebuilt)
    }
    /// The bodies whose date or bytes moved.
    pub(super) fn bodies(&self) -> impl Iterator<Item = &(On, CommitId)> {
        self.rewritten.iter().chain(&self.moved)
    }
    /// The bodies on `k` whose date moved.
    pub(super) fn moved_on<'a>(&'a self, k: &'a On) -> impl Iterator<Item = CommitId> + 'a {
        self.moved.range((k.clone(), CommitId([0; 32]))..).take_while(move |x| x.0 == *k).map(|x| x.1)
    }
    /// The aspects to date whole, emptied.
    pub(super) fn take_whole(&mut self) -> OrdSet<On> {
        std::mem::take(&mut self.whole)
    }
    /// Whether `k` is to be dated whole.
    pub(super) fn is_whole(&self, k: &On) -> bool {
        self.whole.contains(k)
    }
}
