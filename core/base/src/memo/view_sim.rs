//! A random differential of the memo's promise (`memo`'s doc; notes/engine.md, Derived values):
//! the writer's writes, stretches kept and undone (nested too), clock moves (back too), refreshes
//! and publishes, interleaved with each way of asking, every answer compared with a fresh
//! computation over the state and the time it is asked at:
//! - the writer's reads, of derivations over one another, some failing (`Row`), some over a
//!   store that fails for a while (`Live::broken`), some writing what they read and undoing it
//!   (`Trial`);
//! - reads at the last few views, on threads of their own: between two steps, inside a
//!   computation of the writer's, and with the writer's steps inside theirs (`during`);
//! - an `Effects` over some of the derived values, settled by the writer or handed what a view
//!   gave (`put`): after a `due` each is as computed fresh;
//! - a table of verdicts: each `due` gives exactly the keys whose held state is not their verdict.
//!
//! Values are small, so a key often changes and changes back; prefixes are first read at random
//! points, by the writer or a view.

#![allow(clippy::unwrap_used)]

use super::{Clock, Cutoff, Due, Effects, Horizon, Memo, Stamped, StampedSet, Stamps, Undoable, Verdicts, failed_reads, read_failed, recorded};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

const N: u8 = 4;
const BYTE_KEYS: [&[u8]; 5] = [b"a", b"ab", b"abc", b"b", b"ba"];
const PREFIXES: [&[u8]; 4] = [b"a", b"ab", b"b", b""];

/// The facts at one moment.
#[derive(Clone)]
struct World {
    m: BTreeMap<u8, u8>,
    b: BTreeMap<Vec<u8>, u8>,
}

/// What a reader makes of a derivation that may fail.
fn code(r: Result<u32, ()>) -> u32 {
    r.unwrap_or(99)
}

/// Every derived value, by its pure definition over a state and a time.
mod fresh {
    use super::{BTreeMap, N, PREFIXES, Q, World, code};
    fn v(w: &World, k: u8) -> u32 {
        u32::from(w.m.get(&(k % N)).copied().unwrap_or(0))
    }
    pub fn row_of(v: u32, x: u32, reached: impl Fn(u64) -> bool) -> Result<u32, ()> {
        let alive = v == 1 && !reached(150 + 20 * u64::from(x));
        let late = reached(100 + 20 * u64::from(x));
        if v == 3 { Err(()) } else { Ok(u32::from(v == 2) * 4 + u32::from(late) * 2 + u32::from(alive)) }
    }
    pub fn scan_of(b: &BTreeMap<Vec<u8>, u8>, p: &[u8]) -> u32 {
        b.iter().filter(|(k, _)| k.starts_with(p)).map(|(_, v)| u32::from(*v) + 1).sum()
    }
    fn row(w: &World, t: u64, k: u8) -> Result<u32, ()> {
        row_of(v(w, k), v(w, k + 1), |at| t >= at)
    }
    fn rows(w: &World, t: u64, k: u8) -> Result<u32, ()> {
        Ok(row(w, t, k)? * 8 + row(w, t, k + 1)?)
    }
    pub fn verdict(w: &World, t: u64, k: u8) -> u32 {
        code(row(w, t, k)) * 2 + of(w, t, Q::Timed(k))
    }
    pub fn of(w: &World, t: u64, q: Q) -> u32 {
        let pair = |k| v(w, k) * 10 + v(w, k + 2);
        match q {
            Q::Row(k) => code(row(w, t, k)),
            Q::Pair(k) => pair(k),
            Q::Rows(k) => code(rows(w, t, k)),
            Q::Sum => (0..N).map(pair).sum::<u32>() + code(rows(w, t, 0)) * 1000,
            Q::Scan(i) => scan_of(&w.b, PREFIXES[usize::from(i)]),
            Q::Timed(k) => u32::from(t < 120 + 30 * u64::from(v(w, k))),
            Q::Trial(k) => {
                let mut inside = w.clone();
                inside.m.insert((k + 1) % N, super::tried(v(w, k)));
                code(rows(&inside, t, k)) * 100 + v(w, k + 1)
            }
        }
    }
}

/// What a trial writes, having read `v`.
fn tried(v: u32) -> u8 {
    ((v + 1) % 4) as u8
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum Q {
    Row(u8),
    Pair(u8),
    Rows(u8),
    Sum,
    Scan(u8),
    Timed(u8),
    Trial(u8),
}

type Hook = Box<dyn FnOnce()>;

thread_local! {
    /// Run at this thread's read that many reads on (`during`).
    static DURING: RefCell<Option<(u64, Hook)>> = const { RefCell::new(None) };
}

/// `f`, with `hook` run inside it at its read `n`, if it makes as many.
fn during<T>(n: u64, hook: Hook, f: impl FnOnce() -> T) -> T {
    DURING.with(|d| *d.borrow_mut() = Some((n, hook)));
    let out = f();
    DURING.with(|d| d.borrow_mut().take());
    out
}

/// A fact is read: between its stamp and its value, where a wrong order would show.
fn reading_now() {
    let run = DURING.with(|d| {
        let mut d = d.borrow_mut();
        match d.as_mut() {
            Some((n, _)) if *n > 0 => {
                *n -= 1;
                None
            }
            _ => d.take(),
        }
    });
    if let Some((_, hook)) = run {
        hook();
    }
}

/// `f`'s value, if no read of it failed.
fn sound<T>(f: impl FnOnce() -> T) -> Option<T> {
    let before = failed_reads();
    let out = f();
    (failed_reads() == before).then_some(out)
}

/// The containers as the writer or a view has them, and the derived values over them, which all share.
struct Live {
    /// Put back by value when a stretch is undone, as `subjects` and `held`; `b` by writes of its own: the two kinds.
    m: Stamped<u8, u8>,
    b: BTreeMap<Vec<u8>, u8>,
    bs: Stamps,
    /// The keys of `b` written in the stretches open, in order.
    wrote: Vec<Vec<u8>>,
    subjects: StampedSet<u8>,
    /// What the table's acts keep.
    held: BTreeMap<u8, u32>,
    /// Reads of the store (a `Row`'s, a `Scan`'s) fail for now.
    broken: Arc<AtomicBool>,
    clock: Clock,
    row: Cutoff<u8, u32>,
    pair: Memo<u8, u32>,
    rows: Memo<u8, u32>,
    sum: Memo<(), u32>,
    scan: Memo<u8, u32>,
    timed: Memo<u8, u32>,
    trial: Memo<u8, u32>,
}

/// A stretch open, and what its undo puts back.
struct Open {
    stretch: Undoable,
    m: Stamped<u8, u8>,
    b: BTreeMap<Vec<u8>, u8>,
    wrote: usize,
    subjects: StampedSet<u8>,
    held: BTreeMap<u8, u32>,
}

impl Live {
    fn new() -> Live {
        Live {
            m: Stamped { map: BTreeMap::new(), stamps: Stamps::named("sim m").restored() },
            b: BTreeMap::new(),
            bs: Stamps::named("sim b"),
            wrote: Vec::new(),
            subjects: StampedSet { set: BTreeSet::new(), stamps: Stamps::named("sim subjects").restored() },
            held: BTreeMap::new(),
            broken: Arc::default(),
            clock: Clock::default(),
            row: Cutoff::new("sim row"),
            pair: Memo::new("sim pair"),
            rows: Memo::new("sim rows"),
            sum: Memo::new("sim sum"),
            scan: Memo::new("sim scan"),
            timed: Memo::new("sim timed"),
            trial: Memo::new("sim trial"),
        }
    }

    /// A view's: the facts as they are, the derived values shared.
    fn share(&self) -> Live {
        Live {
            m: self.m.clone(),
            b: self.b.clone(),
            bs: self.bs.clone(),
            wrote: Vec::new(),
            subjects: self.subjects.clone(),
            held: BTreeMap::new(),
            broken: self.broken.clone(),
            clock: self.clock.share(),
            row: self.row.share(),
            pair: self.pair.share(),
            rows: self.rows.share(),
            sum: self.sum.share(),
            scan: self.scan.share(),
            timed: self.timed.share(),
            trial: self.trial.share(),
        }
    }

    fn world(&self) -> World {
        World { m: self.m.map.clone(), b: self.b.clone() }
    }

    fn get(&self, k: u8) -> u32 {
        let v = self.m.get(&(k % N)).copied();
        reading_now();
        u32::from(v.unwrap_or(0))
    }

    /// Whether the store answers a read.
    fn store_read(&self) -> bool {
        reading_now();
        let broken = self.broken.load(Ordering::Relaxed);
        if broken {
            read_failed();
        }
        !broken
    }

    fn row_of(&self, k: u8) -> Result<u32, ()> {
        let stored = self.store_read();
        let (v, x) = (self.get(k), self.get(k + 1));
        if stored { fresh::row_of(v, x, |t| self.clock.reached(t)) } else { Ok(7) }
    }

    fn row(&self, k: u8) -> Result<u32, ()> {
        Cutoff::get_in(&mut &*self, |l| &l.row, &(k % N), |l, k| l.row_of(*k))
    }

    fn pair(&self, k: u8) -> u32 {
        self.pair.get(&k, || self.get(k) * 10 + self.get(k + 2))
    }

    fn rows(&self, k: u8) -> Result<u32, ()> {
        Memo::get_in(&mut &*self, |l| &l.rows, &k, |l| Ok(l.row(k)? * 8 + l.row(k + 1)?))
    }

    fn timed(&self, k: u8) -> u32 {
        self.timed.get(&k, || u32::from(!self.clock.reached(120 + 30 * u64::from(self.get(k)))))
    }

    fn verdict(&self, k: u8) -> u32 {
        code(self.row(k)) * 2 + self.timed(k)
    }

    /// Any but a trial, which writes.
    fn ask(&self, q: Q) -> u32 {
        match q {
            Q::Row(k) => code(self.row(k)),
            Q::Pair(k) => self.pair(k),
            Q::Rows(k) => code(self.rows(k)),
            Q::Sum => self.sum.get(&(), || (0..N).map(|k| self.pair(k)).sum::<u32>() + code(self.rows(0)) * 1000),
            Q::Scan(i) => self.scan.get(&i, || {
                let p = PREFIXES[usize::from(i)];
                self.bs.read_prefix(p);
                if self.store_read() { fresh::scan_of(&self.b, p) } else { 7 }
            }),
            Q::Timed(k) => self.timed(k),
            Q::Trial(_) => unreachable!("a trial at a view"),
        }
    }

    /// The writer's ask.
    fn ask_mut(&mut self, q: Q) -> u32 {
        let Q::Trial(k) = q else { return self.ask(q) };
        let r = Memo::get_in(self, |l| &l.trial, &k, |l| {
            let v = l.get(k);
            let s = l.start();
            l.m.insert((k + 1) % N, tried(v));
            let inside = code(l.rows(k));
            l.end(s, true);
            Ok::<u32, ()>(inside * 100 + l.get(k + 1))
        });
        r.unwrap()
    }

    /// Key `key` of `b` is `v` now.
    fn write_b(&mut self, key: &[u8], v: Option<u8>) {
        let was = match v {
            Some(v) => self.b.insert(key.to_vec(), v),
            None => self.b.remove(key),
        };
        if was != v {
            self.bs.wrote_bytes(key, v.is_some());
            self.wrote.push(key.to_vec());
        }
    }

    fn start(&self) -> Open {
        Open { stretch: Undoable::start(), m: self.m.clone(), b: self.b.clone(), wrote: self.wrote.len(), subjects: self.subjects.clone(), held: self.held.clone() }
    }

    /// Ends `s`, undone or kept.
    fn end(&mut self, s: Open, undo: bool) {
        if undo {
            (self.m, self.b, self.subjects, self.held) = (s.m, s.b, s.subjects, s.held);
            self.wrote.split_off(s.wrote).iter().for_each(|k| self.bs.wrote_bytes(k, false));
        }
        s.stretch.end(undo);
    }
}

/// A committed view.
struct View {
    horizon: Arc<Horizon>,
    live: Live,
    w: World,
}

impl View {
    /// `q` read here, judging at `t`.
    fn read(&self, t: u64, q: Q) -> u32 {
        let _j = self.live.clock.judging(t);
        self.horizon.read(|| self.live.ask(q))
    }

    /// `read`, as it must be.
    fn check(&self, t: u64, q: Q, at: &str) {
        if let Some(got) = sound(|| self.read(t, q)) {
            assert_eq!(got, fresh::of(&self.w, t, q), "{at}: a view's {q:?} at {t}");
        }
    }
}

/// A view's read on a thread of its own, stopped partway while the writer goes on.
struct Stopped {
    go: mpsc::Sender<()>,
    thread: std::thread::JoinHandle<()>,
}

impl Stopped {
    /// `read` begun and stopped at its read `n`; none where it came to its end.
    fn at(n: u64, read: impl FnOnce() + Send + 'static) -> Option<Stopped> {
        let ((here, stopped), (go, went)) = (mpsc::channel(), mpsc::channel());
        let hook = move || {
            here.send(()).unwrap();
            let _ = went.recv();
        };
        let thread = std::thread::spawn(move || during(n, Box::new(hook), read));
        match stopped.recv() {
            Ok(()) => Some(Stopped { go, thread }),
            Err(_) => {
                join(thread);
                None
            }
        }
    }

    fn finish(self) {
        self.go.send(()).unwrap();
        join(self.thread);
    }
}

fn join(t: std::thread::JoinHandle<()>) {
    if let Err(e) = t.join() {
        std::panic::resume_unwind(e);
    }
}

/// One seed's run: `steps` random steps.
fn run(seed: u64, steps: usize) {
    let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut next = |n: u64| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng % n
    };
    let mut live = Live::new();
    let mut now = 100u64;
    live.clock.set(now);
    let mut views: Vec<Arc<View>> = Vec::new();
    let mut stopped: Option<Stopped> = None;
    let mut open: Vec<Open> = Vec::new();
    let mut table: Verdicts<u8, u32> = Verdicts::new("sim verdicts", 1, live.subjects.feed(), live.subjects.removals());
    let mut fx: Effects<Q, u32> = Effects::new("sim effects");
    // each followed value as last settled (none: never, or over a failed read)
    let mut kept: BTreeMap<Q, Option<u32>> = BTreeMap::new();
    for step in 0..steps {
        let k = next(u64::from(N)) as u8;
        let q = match next(7) {
            0 => Q::Row(k),
            1 => Q::Pair(k),
            2 => Q::Rows(k),
            3 => Q::Sum,
            4 => Q::Scan(next(PREFIXES.len() as u64) as u8),
            5 => Q::Timed(k),
            _ => Q::Trial(k),
        };
        let at = format!("seed {seed} step {step}");
        let view = (!views.is_empty()).then(|| views[next(views.len() as u64) as usize].clone());
        // (a trial writes: at a view, another)
        let (vq, vt) = (if let Q::Trial(k) = q { Q::Rows(k) } else { q }, (now + next(120)).saturating_sub(60));
        match next(32) {
            0..=4 => drop(live.m.insert(k, next(4) as u8)),
            5 => drop(live.m.remove(&k)),
            6 | 7 => {
                let v = (next(3) > 0).then(|| next(2) as u8);
                live.write_b(BYTE_KEYS[next(BYTE_KEYS.len() as u64) as usize], v);
            }
            8 => drop(if next(3) > 0 { live.subjects.insert(k) } else { live.subjects.remove(&k) }),
            // every key, or enough others gone that the removals' stamps are pruned
            9 => match next(6) {
                0 => live.m.stamps.wrote_all(),
                1 => (100..170u8).for_each(|x| live.m.stamps.wrote(&x, false)),
                _ => {}
            },
            10 | 11 => {
                // forward mostly, back at times
                now = if next(4) == 0 { now.saturating_sub(next(60)) } else { now + next(40) };
                live.clock.set(now);
            }
            12 => live.broken.store(next(3) == 0, Ordering::Relaxed),
            13 | 14 if open.len() < 2 => open.push(live.start()),
            13..=15 => {
                if let Some(s) = open.pop() {
                    live.end(s, next(3) > 0);
                }
            }
            16 => {
                let _ = Cutoff::refresh_in(&mut &live, |l| &l.row, |l, k| l.row_of(*k));
            }
            // (between two transactions)
            17 | 18 if open.is_empty() => {
                let mut due = Due::default();
                live.row.freeze(&mut due);
                let (w, live) = (live.world(), live.share());
                views.push(Arc::new(View { horizon: Horizon::publish(due), live, w }));
                if views.len() > 3 {
                    views.remove(0);
                }
            }
            17..=20 => {
                // the writer's own, at its time or another, a view's read inside it
                let (w, t) = (live.world(), if next(3) == 0 { vt } else { now });
                let inside = view.filter(|_| next(2) == 0).map(|v| {
                    let (at, vq, vt) = (at.clone(), [vq, Q::Sum][next(2) as usize], vt);
                    Box::new(move || join(std::thread::spawn(move || v.check(vt, vq, &at)))) as Hook
                });
                let _j = live.clock.judging(t);
                let mut ask = || live.ask_mut(q);
                let got = sound(|| match inside {
                    Some(hook) => during(next(6), hook, ask),
                    None => ask(),
                });
                assert!(got.is_none_or(|v| v == fresh::of(&w, t, q)), "{at}: the writer's {q:?} at {t}: {got:?}");
            }
            21..=23 => {
                let Some(v) = view else { continue };
                join(std::thread::spawn(move || v.check(vt, vq, &at)));
            }
            24 | 25 => match (stopped.take(), view) {
                (Some(s), _) => s.finish(),
                (None, Some(v)) => stopped = Stopped::at(next(6), move || v.check(vt, vq, &at)),
                _ => {}
            },
            26 => {
                fx.want(q);
                kept.entry(q).or_default();
            }
            27 if next(3) == 0 => {
                fx.unwant(&q);
                kept.remove(&q);
            }
            // a followed value read at a view, and handed over
            27 => {
                let Some(v) = view.filter(|_| kept.contains_key(&vq)) else { continue };
                let (got, read) = recorded(|| sound(|| v.read(vt, vq)));
                fx.put(&vq, got.unwrap_or(7), read, v.horizon.stamp());
                kept.insert(vq, got);
            }
            28 | 29 => {
                let w = live.world();
                for k in kept.keys() {
                    assert!(fx.current(k).is_none_or(|c| c == fresh::of(&w, now, *k)), "{at}: current {k:?} at {now}");
                }
                let quiet = !fx.may_be_due();
                for k in fx.due() {
                    assert!(!quiet, "{at}: {k:?} due though nothing may be");
                    let mut moved = None;
                    match sound(|| moved = fx.settle(&k, || live.ask_mut(k))) {
                        Some(()) => {
                            if let Some((_, v)) = moved {
                                kept.insert(k, Some(v));
                            }
                        }
                        None => drop(kept.insert(k, None)),
                    }
                }
                for (k, v) in &kept {
                    // (one settled over a failed read is due again)
                    assert!(v.is_none_or(|v| v == fresh::of(&w, now, *k)), "{at}: followed {k:?} at {now}: {v:?}");
                    assert!(v.is_some() || fx.may_be_due(), "{at}: {k:?} has no value and is not due");
                }
            }
            _ => {
                let w = live.world();
                let quiet = !table.may_be_due();
                let given = sound(|| table.due(&mut live, |l, k| l.subjects.contains(k), |l, k| l.verdict(*k), |l, k, v| l.held.get(k) == Some(v)));
                // (the transaction fails with its read, and acts on nothing)
                let Some(given) = given else { continue };
                let want: Vec<(u8, u32)> = live.subjects.set.iter().map(|k| (*k, fresh::verdict(&w, now, *k))).filter(|(k, v)| live.held.get(k) != Some(v)).collect();
                assert_eq!(given, want, "{at}: the acts owed at {now}");
                assert!(!quiet || want.is_empty(), "{at}: acts owed though nothing may be due");
                for (k, v) in given {
                    if next(4) > 0 {
                        live.held.insert(k, v);
                    }
                }
            }
        }
    }
    if let Some(s) = stopped {
        s.finish();
    }
    while let Some(s) = open.pop() {
        live.end(s, true);
    }
}

// notes/engine.md, Derived values. At the size that finds each fault planted in the memo
// (notes/test-harnesses.md, The memo's promise).
#[test]
fn every_answer_is_a_fresh_ones() {
    for seed in 1..=150 {
        run(seed, 400);
    }
}

// The same over more histories, other ones at each gate.
#[test]
#[ignore = "property"]
fn every_answer_is_a_fresh_ones_large() {
    use crate::testenv::{Seeds, large};
    Seeds::from_env("OSIS_MEMO_START", "OSIS_MEMO_SEEDS", large(1000..41_000)).run("every_answer_is_a_fresh_ones_large", |s| format!("OSIS_MEMO_START={s} OSIS_MEMO_SEEDS=1"), |s| run(s, 400));
}
