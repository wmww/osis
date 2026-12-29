//! What a commit's keys take to be its actor's (spec/actors.md §4.2): nothing, or that it gets past some successions.

use crate::unit::Beside;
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

/// Whose a commit is, by its keys, at the ends of its author's. The same for every commit signed alike.
#[derive(Clone, Debug)]
pub(super) enum Auth {
    /// Where it gets past all of `own`, what is asked where it has a key on the line of an end; and, where that is not every one, at all but
    /// those of these places, past what is asked beside them.
    All { own: Vec<Ask>, beside: Option<(Vec<usize>, Arc<Beside>)> },
    /// Where it gets past all that is asked at one end.
    One(Vec<Option<Vec<Ask>>>),
}

impl PartialEq for Auth {
    /// Whether they are surely the same.
    fn eq(&self, o: &Auth) -> bool {
        match (self, o) {
            (Auth::All { own, beside }, Auth::All { own: o, beside: b }) => {
                own == o && match (beside, b) {
                    (None, None) => true,
                    (Some((at, x)), Some((a, y))) => at == a && Arc::ptr_eq(x, y),
                    _ => false,
                }
            }
            (Auth::One(x), Auth::One(y)) => x == y,
            _ => false,
        }
    }
}

impl Default for Auth {
    /// By no key of its author's.
    fn default() -> Auth {
        Auth::One(vec![])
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
    pub(super) fn yes() -> Auth {
        Auth::All { own: vec![], beside: None }
    }
    /// All that is asked of it where it has a key.
    fn own(&self) -> impl Iterator<Item = &Ask> {
        let (own, one) = match self {
            Auth::All { own, .. } => (own.as_slice(), [].as_slice()),
            Auth::One(ends) => ([].as_slice(), ends.as_slice()),
        };
        own.iter().chain(one.iter().flatten().flatten())
    }
    /// What it is asked at each end it has no key of.
    fn beside(&self) -> impl Iterator<Item = Option<&Vec<SuccessionId>>> {
        let of = if let Auth::All { beside, .. } = self { beside.as_ref() } else { None };
        of.into_iter().flat_map(|(at, b)| b.but(at))
    }
    /// The successions a word against which may be asked for.
    pub(super) fn asks(&self) -> BTreeSet<SuccessionId> {
        self.own().map(|a| a.by).chain(self.beside().flatten().flatten().copied()).collect()
    }
    /// Those before which what came at `received` came, on a line it has a key of.
    pub(super) fn before(&self, received: u64) -> BTreeSet<SuccessionId> {
        self.own().filter(|a| received <= a.late).map(|a| a.by).collect()
    }
    /// Those of them whose date takes that, where they may.
    pub(super) fn dated(&self, received: u64) -> BTreeSet<SuccessionId> {
        self.own().filter(|a| a.until < received && received <= a.late).map(|a| a.by).collect()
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
        match self {
            Auth::All { own, .. } => own.iter().all(|a| Auth::past(a, received, s)) && self.beside().all(|e| e.is_some_and(|l| l.iter().all(|c| s.word(c)))),
            Auth::One(ends) => ends.iter().flatten().any(|l| l.iter().all(|a| Auth::past(a, received, s))),
        }
    }
    /// Whether it does by the keys alone.
    pub(super) fn is_plain(&self) -> bool {
        self.holds(u64::MAX, &mut Silent)
    }
    /// Those it does not get past.
    pub(super) fn lacks(&self, received: u64, s: &mut impl Says) -> BTreeSet<SuccessionId> {
        let mut out: BTreeSet<SuccessionId> = self.own().filter(|a| !Auth::past(a, received, s)).map(|a| a.by).collect();
        out.extend(self.beside().flatten().flatten().filter(|c| !s.word(c)));
        out
    }
}
