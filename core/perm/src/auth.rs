//! What a commit's keys take to be its actor's (spec/actors.md §4.2): nothing, or words.

use osis_base::{SuccessionId};
use std::collections::BTreeSet;
use std::sync::Arc;

/// How a commit's keys answer whose it is (spec/actors.md §4.2), by when it came and the words for it: the first test is
/// what is asked. The same for every commit signed alike.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Auth(pub(super) Arc<Vec<Test>>);

/// What is asked at one set: where nothing replaces it, that the commit is of that set; else for each kind of what does, whole
/// and lower, that it gets past each of them (`Asked::any`: past one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Test {
    pub here: bool,
    pub asked: Vec<Asked>,
}

/// Several successions a commit is to get past, listed once for all that is asked about them. Past one: it came in time (`timed`:
/// that may be), or a word stands, or a later test holds, by the one's place in the list; to that one a word says nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Asked {
    pub of: Arc<Gave>,
    pub any: bool,
    pub timed: bool,
    /// The places of those for which it is not, though it is for the others.
    pub untimed: Vec<usize>,
    pub next: Vec<(usize, usize)>,
}

/// Successions of one kind, each with the last ms by which what came was in time, and by which it came before it, unless its
/// date takes that.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub(super) struct Gave {
    pub all: Vec<(SuccessionId, u64, u64)>,
    /// What came by then is in time for each.
    pub first: u64,
}

impl Asked {
    /// Each of them: until when and how late it lets a commit by, and the later test that does.
    fn each(&self) -> impl Iterator<Item = (SuccessionId, u64, u64, Option<usize>)> + '_ {
        let mut next = self.next.iter().peekable();
        self.of.all.iter().enumerate().map(move |(i, &(by, until, late))| {
            let (until, late) = if self.timed && self.untimed.binary_search(&i).is_err() { (until, late) } else { (0, 0) };
            (by, until, late, next.next_if(|n| n.0 == i).map(|n| n.1))
        })
    }
}

impl Auth {
    pub fn yes() -> Auth {
        Auth(Arc::new(vec![Test { here: true, asked: vec![] }]))
    }
    pub(super) fn each(&self) -> impl Iterator<Item = (SuccessionId, u64, u64, Option<usize>)> + '_ {
        self.0.iter().flat_map(|t| &t.asked).flat_map(Asked::each)
    }
    /// The successions a word against which may be asked for, of what came at `received`.
    pub fn asks(&self, received: u64) -> BTreeSet<SuccessionId> {
        self.each().filter(|t| t.1 < received && t.3.is_none()).map(|t| t.0).collect()
    }
    /// The successions whose date takes what came at `received`, where they may: it came after that, and before them.
    pub fn dated(&self, received: u64) -> BTreeSet<SuccessionId> {
        let timed = self.0.iter().flat_map(|t| &t.asked).filter(|a| a.timed && a.of.first < received);
        timed.flat_map(Asked::each).filter(|t| t.1 < received && received <= t.2).map(|t| t.0).collect()
    }
    /// Whether it holds for what came at `received`, `word` saying whether one against a succession stands, whatever a
    /// succession's date may take being taken.
    pub fn holds(&self, received: u64, word: impl FnMut(&SuccessionId) -> bool) -> bool {
        self.holds_by(received, word, |_| true)
    }
    /// `holds`, `takes` saying whether the date of a succession takes what came after it.
    pub fn holds_by(&self, received: u64, mut word: impl FnMut(&SuccessionId) -> bool, mut takes: impl FnMut(&SuccessionId) -> bool) -> bool {
        // (a test names only later ones)
        let mut out = vec![false; self.0.len()];
        for (n, t) in self.0.iter().enumerate().rev() {
            let mut past = |a: &Asked| {
                if a.timed && a.untimed.is_empty() && received <= a.of.first {
                    return true;
                }
                let mut one = |(by, until, late, next): (SuccessionId, u64, u64, Option<usize>)| {
                    crate::count::walked(1);
                    received <= until || next.is_some_and(|n| out.get(n) == Some(&true)) || received <= late && !takes(&by) || next.is_none() && word(&by)
                };
                if a.any { a.each().any(&mut one) } else { a.each().all(&mut one) }
            };
            let ok = if t.asked.is_empty() { t.here } else { t.asked.iter().all(&mut past) };
            if let Some(x) = out.get_mut(n) {
                *x = ok;
            }
        }
        out.first().copied().unwrap_or(false)
    }
    /// The successions against which a word is missing, of what came at `received`, where it does not hold.
    pub fn lacks(&self, received: u64, mut word: impl FnMut(&SuccessionId) -> bool, mut takes: impl FnMut(&SuccessionId) -> bool) -> BTreeSet<SuccessionId> {
        let mut out = BTreeSet::new();
        let (mut seen, mut todo) = (BTreeSet::new(), vec![0]);
        while let Some(n) = todo.pop() {
            let Some(t) = self.0.get(n).filter(|_| seen.insert(n)) else { continue };
            for a in &t.asked {
                let mut had = |t: &(SuccessionId, u64, u64, Option<usize>)| received <= t.1 || received <= t.2 && !takes(&t.0);
                if a.any && a.each().any(|t| had(&t)) {
                    continue;
                }
                for t in a.each().filter(|t| a.any || !had(t)) {
                    match t.3 {
                        Some(n) => todo.push(n),
                        None if !word(&t.0) => _ = out.insert(t.0),
                        None => {}
                    }
                }
            }
        }
        out
    }
    /// The last ms at which what came then needs no word (0: never).
    pub fn until(&self) -> u64 {
        let mut out = vec![0; self.0.len()];
        for (n, t) in self.0.iter().enumerate().rev() {
            let past = |a: &Asked| {
                if !a.any && !a.timed && a.next.len() < a.of.all.len() {
                    return 0;
                }
                let each = a.each().map(|(_, until, _, next)| until.max(next.and_then(|n| out.get(n).copied()).unwrap_or(0)));
                if a.any { each.max().unwrap_or(0) } else { each.min().unwrap_or(u64::MAX) }
            };
            let v = if t.asked.is_empty() { if t.here { u64::MAX } else { 0 } } else { t.asked.iter().map(past).min().unwrap_or(0) };
            if let Some(x) = out.get_mut(n) {
                *x = v;
            }
        }
        out.first().copied().unwrap_or(0)
    }
}
