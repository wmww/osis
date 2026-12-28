//! Phase timers for scale tests. A thread records spans once it has called `take` (tests call it
//! to reset before measuring); until then every span is one thread-local read. Always compiled, so
//! test and non-test builds share one set of artifacts. Spans nest and count inclusively, per thread.
//!
//! A world stepping many nodes on one thread splits each phase by node: the harness holds `node(i)`
//! while it steps node `i`, and each phase is also recorded under `"{name} @node {i}"`.

use std::cell::{Cell, RefCell};
use crate::hash::Ids;
use std::collections::HashMap;
use std::time::{Duration, Instant};

thread_local! {
    static ON: Cell<bool> = const { Cell::new(false) };
    /// `paused` calls running on this thread.
    static PAUSED: Cell<u32> = const { Cell::new(0) };
    static COSTS: RefCell<HashMap<Name, (Duration, u64), Ids>> = RefCell::default();
    /// Each name's address to its phase: the first name seen with its text.
    static CANON: RefCell<HashMap<Name, Name, Ids>> = RefCell::default();
    /// Each text named to its phase (read only when an address is first seen).
    static TEXTS: RefCell<HashMap<&'static str, Name>> = RefCell::default();
    static SCOPE: Cell<Option<&'static str>> = const { Cell::new(None) };
    static NODE: Cell<Option<usize>> = const { Cell::new(None) };
    static LABELS: RefCell<HashMap<(Name, Label), &'static str, Ids>> = RefCell::default();
}

/// A phase name, compared and hashed by its address, so a record hashes a pointer and never
/// compares text; equal texts at two addresses are one phase (`canon`).
#[derive(Clone, Copy)]
struct Name(&'static str);

impl PartialEq for Name {
    fn eq(&self, o: &Name) -> bool {
        std::ptr::eq(self.0, o.0)
    }
}

impl Eq for Name {}

impl std::hash::Hash for Name {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        h.write_usize(self.0.as_ptr() as usize);
    }
}

/// The phase `name` records under: the first name seen with its text.
fn canon(name: &'static str) -> Name {
    if let Some(n) = CANON.with(|c| c.borrow().get(&Name(name)).copied()) {
        return n;
    }
    let n = TEXTS.with(|t| *t.borrow_mut().entry(name).or_insert(Name(name)));
    CANON.with(|c| c.borrow_mut().insert(Name(name), n));
    n
}

/// What a phase's split label adds to its name.
#[derive(PartialEq, Eq, Hash)]
enum Label {
    Node(usize),
    By(Name),
}

/// The interned `&'static str` naming phase `name` split by `key` (each made once per thread).
fn label(name: &'static str, key: Label) -> &'static str {
    LABELS.with(|l| {
        *l.borrow_mut().entry((canon(name), key)).or_insert_with_key(|(Name(n), k)| {
            Box::leak(match k {
                Label::Node(i) => format!("{n} @node {i}"),
                Label::By(Name(by)) => format!("{n} <- {by}"),
            }.into_boxed_str())
        })
    })
}

/// Records `f` on phase `name`, then on its node's label when one is held.
fn record(name: &'static str, f: impl Fn(&mut (Duration, u64))) {
    COSTS.with(|c| {
        let mut c = c.borrow_mut();
        f(c.entry(canon(name)).or_default());
        if let Some(i) = NODE.with(Cell::get) {
            f(c.entry(canon(label(name, Label::Node(i)))).or_default());
        }
    });
}

/// While the returned guard lives, every phase this thread records is also recorded under
/// `"{name} @node {i}"`. Set where a harness steps node `i`; nests (the inner node wins).
pub fn node(i: usize) -> NodeGuard {
    NodeGuard(on().then(|| NODE.with(|n| n.replace(Some(i)))))
}

pub struct NodeGuard(Option<Option<usize>>);

impl Drop for NodeGuard {
    fn drop(&mut self) {
        if let Some(was) = self.0 {
            NODE.with(|n| n.set(was));
        }
    }
}

pub struct Span(Option<(&'static str, Instant)>);

#[inline]
pub fn span(name: &'static str) -> Span {
    Span(ON.with(Cell::get).then(|| (name, Instant::now())))
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some((name, start)) = self.0 {
            let d = start.elapsed();
            record(name, |e| {
                e.0 += d;
                e.1 += 1;
            });
        }
    }
}

/// Adds `n` to phase `name`'s count, with no time: work counted by size, not by call.
pub fn count(name: &'static str, n: u64) {
    if ON.with(Cell::get) {
        record(name, |e| e.1 += n);
    }
}

/// Raises phase `name`'s count to `n` where below it: the most held at once, not a sum.
pub fn peak(name: &'static str, n: u64) {
    if ON.with(Cell::get) {
        record(name, |e| e.1 = e.1.max(n));
    }
}

/// Whether this thread records (tests that `take`): a diagnostic costing more than a count runs
/// only then.
pub fn on() -> bool {
    ON.with(Cell::get)
}

/// `count` under `"{name} <- {by}"`: what moved a phase, per cause (each label made once).
pub fn count_by(name: &'static str, by: &'static str, n: u64) {
    if on() {
        count(label(name, Label::By(canon(by))), n);
    }
}

/// Runs `f` with `count_scoped` counting under its innermost scope too: which module's work a
/// shared counter (store rows) is.
pub fn scoped<T>(scope: &'static str, f: impl FnOnce() -> T) -> T {
    if !on() {
        return f();
    }
    let was = SCOPE.with(|c| c.replace(Some(scope)));
    let r = f();
    SCOPE.with(|c| c.set(was));
    r
}

/// `count`, and `count_by` under the innermost `scoped` scope if any.
pub fn count_scoped(name: &'static str, n: u64) {
    count(name, n);
    if let Some(scope) = SCOPE.with(Cell::get) {
        count_by(name, scope, n);
    }
}

/// The time and count per phase since the last `take` on this thread; the first call turns
/// recording on for this thread (and returns nothing).
pub fn take() -> Vec<(&'static str, Duration, u64)> {
    ON.with(|on| on.set(true));
    let mut taken: Vec<_> = COSTS.with(|c| std::mem::take(&mut *c.borrow_mut()).into_iter().map(|(Name(k), (d, n))| (k, d, n)).collect());
    taken.sort_unstable_by_key(|x| x.0);
    taken
}

/// Runs `f` with this thread's recording off (debug checks: their work is not the measured code's).
pub fn paused<T>(f: impl FnOnce() -> T) -> T {
    struct Unpause(bool);
    impl Drop for Unpause {
        fn drop(&mut self) {
            ON.with(|on| on.set(self.0));
            PAUSED.with(|p| p.set(p.get() - 1));
        }
    }
    PAUSED.with(|p| p.set(p.get() + 1));
    let _r = Unpause(ON.with(|on| on.replace(false)));
    f()
}

/// Whether this thread runs inside `paused` (a debug check): what it does there changes no count
/// of the measured code's, including which follows that code's own writes owe (`memo::Quiet`).
pub fn pausing() -> bool {
    PAUSED.with(|p| p.get() > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn counted() -> BTreeMap<&'static str, u64> {
        take().into_iter().map(|(k, _, n)| (k, n)).collect()
    }

    // notes/test-harnesses.md, Counting
    /// One thread stepping two nodes: each phase split by the node stepped, outside any node only
    /// the total; a span counts like a count.
    #[test]
    fn counts_split_by_node() {
        take();
        count("work", 1);
        {
            let _n = node(0);
            count("work", 2);
            let _s = span("step");
        }
        {
            let _n = node(1);
            count("work", 5);
            let _inner = node(0);
            count("work", 7);
        }
        count("work", 1);
        assert_eq!(counted(), BTreeMap::from([("step", 1), ("step @node 0", 1), ("work", 16), ("work @node 0", 9), ("work @node 1", 5)]));
        // off until `take`: no node is recorded
        std::thread::spawn(|| {
            let _n = node(3);
            count("work", 1);
            assert_eq!(NODE.with(Cell::get), None);
        })
        .join()
        .unwrap();
    }
}
