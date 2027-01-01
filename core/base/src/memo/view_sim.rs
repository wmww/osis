//! A random differential of the view rule (notes/committed-views.md, Derived values at a
//! view): writer writes, clock moves (back too), refreshes, publishes and reads interleaved with
//! reads at the last few views at times of their own; every answer is compared with a fresh
//! computation over the state it reads (the view's copy at the read's time, or the live state at
//! the writer's). Values are small, so a key often changes and changes back; prefixes are first read at random
//! points, by the writer or a view. An `Effects` follows some of the derived values at the writer:
//! after each `due` and the settles of what it gave, every followed value is what a fresh
//! computation gives, a value it calls current (`current`) is too, and a follower saying nothing
//! may be due (`may_be_due`) has nothing stale. Stretches of writes, nested too, are undone or kept (`Undoable`), all of it
//! going on inside them, the reads at views then from another thread, as a reader beside the writer's transaction.

#![allow(clippy::unwrap_used)]

use super::{Clock, Cutoff, Due, Effects, Horizon, Memo, Stamped, Stamps, Undoable, undoing};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

const N: u8 = 4;
const BYTE_KEYS: [&[u8]; 5] = [b"a", b"ab", b"abc", b"b", b"ba"];
const PREFIXES: [&[u8]; 4] = [b"a", b"ab", b"b", b""];

/// The state a read sees: the writer's live state, or a view's copy.
#[derive(Clone, Default)]
struct World {
    m: BTreeMap<u8, u8>,
    b: BTreeMap<Vec<u8>, u8>,
}

impl World {
    fn v(&self, k: u8) -> u32 {
        u32::from(self.m.get(&(k % N)).copied().unwrap_or(0))
    }
}

thread_local! {
    /// The view's copy while a read at it runs: its values, the live containers' stamps.
    static AT: RefCell<Option<World>> = const { RefCell::new(None) };
}

/// Every derived value, by its pure definition over a state and a time.
mod fresh {
    use super::World;
    pub fn row(w: &World, t: u64, k: u8) -> u32 {
        let (v, x) = (w.v(k), w.v(k + 1));
        let reached = t >= 100 + 20 * u64::from(x);
        let alive = v == 1 && t < 150 + 20 * u64::from(x);
        u32::from(v >= 2) * 4 + u32::from(reached) * 2 + u32::from(alive)
    }
    pub fn pair(w: &World, k: u8) -> u32 {
        w.v(k) * 10 + w.v(k + 2)
    }
    pub fn rows(w: &World, t: u64, k: u8) -> u32 {
        row(w, t, k) * 8 + row(w, t, k + 1)
    }
    pub fn sum(w: &World, t: u64) -> u32 {
        (0..super::N).map(|k| pair(w, k)).sum::<u32>() + rows(w, t, 0) * 1000
    }
    pub fn scan(w: &World, p: &[u8]) -> u32 {
        w.b.iter().filter(|(k, _)| k.starts_with(p)).map(|(_, v)| u32::from(*v) + 1).sum()
    }
    pub fn timed(w: &World, t: u64, k: u8) -> u32 {
        u32::from(t < 120 + 30 * u64::from(w.v(k)))
    }
}

/// The live containers and every derived value over them.
struct Live {
    m: Stamped<u8, u8>,
    b: BTreeMap<Vec<u8>, u8>,
    bs: Stamps,
    /// The keys of `b` written in the stretches open, in order.
    wrote: Vec<Vec<u8>>,
    clock: Clock,
    row: Cutoff<u8, u32>,
    pair: Memo<u8, u32>,
    rows: Memo<u8, u32>,
    sum: Memo<(), u32>,
    scan: Memo<u8, u32>,
    timed: Memo<u8, u32>,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
enum Q {
    Row(u8),
    Pair(u8),
    Rows(u8),
    Sum,
    Scan(u8),
    Timed(u8),
}

impl Live {
    fn new() -> Live {
        Live {
            // put back by value, and by writes of its own: the two kinds of undoable container
            m: Stamped { map: BTreeMap::new(), stamps: Stamps::named("sim m").restored() },
            b: BTreeMap::new(),
            bs: Stamps::named("sim b").undoable(),
            wrote: Vec::new(),
            clock: Clock::default(),
            row: Cutoff::new("sim row"),
            pair: Memo::new("sim pair"),
            rows: Memo::new("sim rows"),
            sum: Memo::new("sim sum"),
            scan: Memo::new("sim scan"),
            timed: Memo::new("sim timed"),
        }
    }

    /// Key `k`'s value: its stamp read live, its value the view's at a view.
    fn get(&self, k: u8) -> u32 {
        let live = u32::from(self.m.get(&(k % N)).copied().unwrap_or(0));
        AT.with(|a| a.borrow().as_ref().map(|w| w.v(k))).unwrap_or(live)
    }

    fn row_of(&self, k: u8) -> u32 {
        let (v, x) = (self.get(k), self.get(k + 1));
        let reached = self.clock.reached(100 + 20 * u64::from(x));
        let end = 150 + 20 * u64::from(x);
        let alive = v == 1 && !self.clock.reached(end);
        u32::from(v >= 2) * 4 + u32::from(reached) * 2 + u32::from(alive)
    }

    fn row(&self, k: u8) -> u32 {
        let mut me = self;
        Cutoff::get_in(&mut me, |l| &l.row, &(k % N), |l, k| Ok::<u32, ()>(l.row_of(*k))).unwrap()
    }

    fn pair(&self, k: u8) -> u32 {
        self.pair.get(&k, || self.get(k) * 10 + self.get(k + 2))
    }

    fn rows(&self, k: u8) -> u32 {
        self.rows.get(&k, || self.row(k) * 8 + self.row(k + 1))
    }

    fn sum(&self) -> u32 {
        self.sum.get(&(), || (0..N).map(|k| self.pair(k)).sum::<u32>() + self.rows(0) * 1000)
    }

    fn scan(&self, i: u8) -> u32 {
        self.scan.get(&i, || {
            let p = PREFIXES[usize::from(i)];
            self.bs.read_prefix(p);
            let live = fresh::scan(&World { m: BTreeMap::new(), b: self.b.clone() }, p);
            AT.with(|a| a.borrow().as_ref().map(|w| fresh::scan(w, p))).unwrap_or(live)
        })
    }

    fn timed(&self, k: u8) -> u32 {
        self.timed.get(&k, || {
            let end = 120 + 30 * u64::from(self.get(k));
            u32::from(!self.clock.reached(end))
        })
    }

    fn ask(&self, q: Q) -> u32 {
        match q {
            Q::Row(k) => self.row(k),
            Q::Pair(k) => self.pair(k),
            Q::Rows(k) => self.rows(k),
            Q::Sum => self.sum(),
            Q::Scan(i) => self.scan(i),
            Q::Timed(k) => self.timed(k),
        }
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

    /// Ends `s`, undone or kept.
    fn end(&mut self, s: Open, undo: bool) {
        if undo {
            self.m = s.m;
            self.b = s.b;
            undoing(|| self.wrote.split_off(s.wrote).iter().for_each(|k| self.bs.wrote_bytes(k, false)));
        }
        s.stretch.end(undo);
    }

    fn world(&self) -> World {
        World { m: self.m.map.clone(), b: self.b.clone() }
    }
}

/// A stretch open, and what its undo puts back.
struct Open {
    stretch: Undoable,
    m: Stamped<u8, u8>,
    b: BTreeMap<Vec<u8>, u8>,
    wrote: usize,
}

fn fresh(w: &World, t: u64, q: Q) -> u32 {
    match q {
        Q::Row(k) => fresh::row(w, t, k),
        Q::Pair(k) => fresh::pair(w, k),
        Q::Rows(k) => fresh::rows(w, t, k),
        Q::Sum => fresh::sum(w, t),
        Q::Scan(i) => fresh::scan(w, PREFIXES[usize::from(i)]),
        Q::Timed(k) => fresh::timed(w, t, k),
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
    let mut views: Vec<(Arc<Horizon>, World)> = Vec::new();
    let mut fx: Effects<Q, u32> = Effects::new("sim effects");
    // each followed value as last settled
    let mut kept: BTreeMap<Q, u32> = BTreeMap::new();
    let mut open: Vec<Open> = Vec::new();
    for step in 0..steps {
        let k = next(u64::from(N)) as u8;
        let q = match next(6) {
            0 => Q::Row(k),
            1 => Q::Pair(k),
            2 => Q::Rows(k),
            3 => Q::Sum,
            4 => Q::Scan(next(PREFIXES.len() as u64) as u8),
            _ => Q::Timed(k),
        };
        let at = format!("seed {seed} step {step}");
        match next(6) {
            0 => fx.want(q),
            1 => {
                fx.unwant(&q);
                kept.remove(&q);
            }
            2 | 3 => {
                let w = live.world();
                for k in kept.keys() {
                    assert!(fx.current(k).is_none_or(|c| c == fresh(&w, now, *k)), "{at}: current {k:?} at {now}");
                }
                let quiet = !fx.may_be_due();
                for k in fx.due() {
                    assert!(!quiet, "{at}: {k:?} due though nothing may be");
                    if let Some((_, v)) = fx.settle(&k, || live.ask(k)) {
                        kept.insert(k, v);
                    }
                }
                for (k, v) in &kept {
                    assert_eq!(*v, fresh(&w, now, *k), "{at}: followed {k:?} at {now}");
                }
            }
            _ => {}
        }
        match next(8) {
            0 if open.len() < 2 => open.push(Open { stretch: Undoable::start(), m: live.m.clone(), b: live.b.clone(), wrote: live.wrote.len() }),
            1 => {
                if let Some(s) = open.pop() {
                    live.end(s, next(3) > 0);
                }
            }
            _ => {}
        }
        match next(15) {
            0..=2 => {
                live.m.insert(k, next(3) as u8);
            }
            3 => {
                let key = BYTE_KEYS[next(BYTE_KEYS.len() as u64) as usize];
                let v = (next(3) > 0).then(|| next(2) as u8);
                live.write_b(key, v);
            }
            4 => {
                // forward mostly, back at times
                now = match next(4) {
                    0 => now.saturating_sub(next(60)),
                    _ => now + next(40),
                };
                live.clock.set(now);
            }
            5 => {
                let mut me = &live;
                Cutoff::refresh_in(&mut me, |l| &l.row, |l, k| Ok::<u32, ()>(l.row_of(*k))).unwrap();
            }
            // (between two transactions)
            6 if open.is_empty() => {
                let mut due = Due::default();
                live.row.freeze(&mut due);
                views.push((Horizon::publish(due), live.world()));
                if views.len() > 3 {
                    views.remove(0);
                }
            }
            7 | 8 => {
                assert_eq!(live.ask(q), fresh(&live.world(), now, q), "{at}: writer {q:?} at {now}");
            }
            _ => {
                let Some(i) = (!views.is_empty()).then(|| next(views.len() as u64) as usize) else { continue };
                let (view, w) = &views[i];
                let t = (now + next(120)).saturating_sub(60);
                let got = match open.is_empty() {
                    true => read_at(&live, view, w, t, q),
                    false => std::thread::scope(|s| s.spawn(|| read_at(&live, view, w, t, q)).join()).unwrap(),
                };
                assert_eq!(got, fresh(w, t, q), "{at}: view {i} of {} {q:?} at {t} (writer at {now})", views.len());
            }
        }
    }
    while let Some(s) = open.pop() {
        live.end(s, true);
    }
}

/// `q` read at `view`, whose state is `w`, judging at `t`.
fn read_at(live: &Live, view: &Arc<Horizon>, w: &World, t: u64, q: Q) -> u32 {
    let _j = live.clock.judging(t);
    AT.with(|a| *a.borrow_mut() = Some(w.clone()));
    let got = view.read(|| live.ask(q));
    AT.with(|a| *a.borrow_mut() = None);
    got
}

// notes/committed-views.md, Derived values at a view. Reads at
// views interleaved at random with the writer's writes, clock moves, refreshes and
// publishes, and with stretches undone, each give what a fresh computation over the view's state at the read's time gives.
#[test]
fn reads_at_views_give_their_views_answers() {
    for seed in 1..=100 {
        run(seed, 300);
    }
}
