//! What a commit's keys take to be its actor's (spec/actors.md §4.2): nothing, or that it gets past some successions.

use osis_base::SuccessionId;
use std::collections::BTreeSet;
use std::sync::Arc;

/// A succession a commit is asked about: the last ms by which what came was in time for it, and by which it came before it, unless its
/// date takes that (0: no matter when).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Ask {
    pub by: SuccessionId,
    pub until: u64,
    pub late: u64,
}

/// Whose a commit is, by its keys, at each end of its author's that is asked: past all of these, or never (none). The same for every
/// commit signed alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Auth {
    ends: Arc<Vec<Option<Vec<Ask>>>>,
    /// Where one end is enough.
    any: bool,
}

impl Default for Auth {
    /// By no key of its author's.
    fn default() -> Auth {
        Auth { ends: Arc::default(), any: true }
    }
}

/// What is asked beside the keys and when it came: whether a word against a succession stands, whether one takes by its date what came
/// after that, and whether one is answered.
pub(super) trait Says {
    fn word(&mut self, s: &SuccessionId) -> bool;
    fn takes(&mut self, s: &SuccessionId) -> bool;
    fn answered(&mut self, s: &SuccessionId) -> bool;
}

/// Nothing is said, and whatever may be taken is.
struct Silent;
impl Says for Silent {
    fn word(&mut self, _: &SuccessionId) -> bool {
        false
    }
    fn takes(&mut self, _: &SuccessionId) -> bool {
        true
    }
    fn answered(&mut self, _: &SuccessionId) -> bool {
        false
    }
}

impl Auth {
    pub fn yes() -> Auth {
        Auth { ends: Arc::default(), any: false }
    }
    pub(super) fn at(ends: Vec<Option<Vec<Ask>>>, any: bool) -> Auth {
        Auth { ends: Arc::new(ends), any }
    }
    pub(super) fn asked(&self) -> impl Iterator<Item = Ask> + '_ {
        self.ends.iter().flatten().flatten().copied()
    }
    /// The successions a word against which may be asked for.
    pub fn asks(&self) -> BTreeSet<SuccessionId> {
        self.asked().map(|a| a.by).collect()
    }
    /// Those before which what came at `received` came.
    pub fn before(&self, received: u64) -> BTreeSet<SuccessionId> {
        self.asked().filter(|a| received <= a.late).map(|a| a.by).collect()
    }
    /// Those of them whose date takes that, where they may.
    pub fn dated(&self, received: u64) -> BTreeSet<SuccessionId> {
        self.asked().filter(|a| a.until < received && received <= a.late).map(|a| a.by).collect()
    }
    fn past(a: &Ask, received: u64, s: &mut impl Says) -> bool {
        if received <= a.until && !s.answered(&a.by) {
            return true;
        }
        crate::count::walked(1);
        a.until < received && received <= a.late && !s.takes(&a.by) && !s.answered(&a.by) || s.word(&a.by)
    }
    /// Whether it holds for what came at `received`.
    pub(super) fn holds(&self, received: u64, s: &mut impl Says) -> bool {
        let mut end = |e: &Option<Vec<Ask>>| e.as_ref().is_some_and(|l| l.iter().all(|a| Auth::past(a, received, s)));
        if self.any { self.ends.iter().any(&mut end) } else { self.ends.iter().all(&mut end) }
    }
    /// Whether it does by the keys alone.
    pub fn is_plain(&self) -> bool {
        self.holds(u64::MAX, &mut Silent)
    }
    /// Those it does not get past.
    pub(super) fn lacks(&self, received: u64, s: &mut impl Says) -> BTreeSet<SuccessionId> {
        self.asked().filter(|a| !Auth::past(a, received, s)).map(|a| a.by).collect()
    }
    /// The last ms at which what came then needs no word (0: never). `worded`: whether somebody speaks against a succession anywhere.
    pub(super) fn until(&self, worded: &dyn Fn(&SuccessionId) -> bool) -> u64 {
        let end = |e: &Option<Vec<Ask>>| e.as_ref().map_or(0, |l| l.iter().map(|a| if worded(&a.by) { 0 } else { a.until }).min().unwrap_or(u64::MAX));
        if self.any { self.ends.iter().map(end).max().unwrap_or(0) } else { self.ends.iter().map(end).min().unwrap_or(u64::MAX) }
    }
}
