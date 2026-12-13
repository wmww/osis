//! Early cutoff per key (`Cutoff`): a value derived per key whose readers move only when it
//! does, not when what it read moved to the same value.

use super::effects::Moved;
use super::{Due, Effects, Horizon, Ids, Lazy, Quiet, Span, Stamped, Unrecorded, depend_spans, hash, lock, reading, recorded_frame, row_moves, spans_hold, starts_later, writes};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard};

/// One derivation per key, kept as a stamped row (`Stamped`) and derived again (`Effects`) when
/// what it read moved: a reader of a key depends on its row alone, so a key whose inputs move
/// often to the same answer (a thing's whole timeline, read for one yes or no) moves none of its
/// readers. A key is followed from the writer's first `get_in` on. Brought up to date at each
/// writer's `get_in` (every key due, not only the one asked) and `refresh_in`. No reader holds
/// over a row not yet brought up to date: the rows' stamps are linked to the cutoff (`Lazy`), so
/// a read of a row whose key is due here counts as moved however the reader is checked, and its
/// rerun's `get_in` refreshes it. A refresh before the readers are checked (an `Effects` owner's
/// `due`: sync's modules, through `Engine::follow`) only keeps the cutoff: a row that moved to
/// the same value moves none of them.
///
/// A row holds over the times its derivation does (`Clock`), and a read of it holds over them
/// too: every read of a row checks the row's interval at its judging time (`Lazy::row_holds`).
/// A row's stamp moves when its value or its interval changes, but for an interval that only
/// starts later (`row_moves`), which narrows the row in place.
///
/// A read at a view (`Horizon::read`) takes a row only when it is valid there: its stamp at most
/// the view's, not due at the view's publish (`freeze`), holding at the read's time. Else it
/// derives the key itself and asks the writer to follow it (its next refresh). It never
/// refreshes, follows or touches the followers.
///
/// Its rows and followers are shared by every handle `share` gives (a committed view's copy of the
/// state).
pub struct Cutoff<K, V>(Arc<Tables<K, V>>);

/// A cutoff's rows and followers (`Cutoff`).
pub struct Tables<K, V> {
    fx: Arc<Shared<K, V>>,
    rows: Mutex<Stamped<K, V>>,
    /// The refresh's fixed point.
    quiet: Mutex<Quiet>,
    /// Keys reads at a view found no valid row for: followed at the next refresh.
    asked: Mutex<BTreeSet<K>>,
}

/// A cutoff's followers, shared with its rows' stamps (`Lazy`).
struct Shared<K, V> {
    inner: Mutex<Inner<K, V>>,
    /// Each row's spans, by its key's hash (`hash`): what a read checks a row's interval by
    /// (`Lazy::row_holds`), never the followers. Written under the rows' lock, with them.
    spans: Mutex<HashMap<u64, Box<[Span]>, Ids>>,
}

struct Inner<K, V> {
    fx: Effects<K, V>,
    /// `writes` when the keys due were last found, and their hashes (`Lazy::stale`); `None`:
    /// since a use of `fx` that may have changed them.
    stale: Option<(u64, Arc<HashSet<u64, Ids>>)>,
}

thread_local! {
    /// The cutoffs whose followers this thread holds (`Shared::hold`), by address.
    static HOLDING: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
}

/// `Cutoff`'s hold of its followers (`Shared::hold`).
struct Fx<'a, K, V> {
    g: MutexGuard<'a, Inner<K, V>>,
    at: usize,
}

impl<K, V> Drop for Fx<'_, K, V> {
    fn drop(&mut self) {
        HOLDING.with(|h| {
            let mut h = h.borrow_mut();
            if let Some(i) = h.iter().rposition(|p| *p == self.at) {
                h.remove(i);
            }
        });
    }
}

impl<K, V> std::ops::Deref for Fx<'_, K, V> {
    type Target = Effects<K, V>;
    fn deref(&self) -> &Effects<K, V> {
        &self.g.fx
    }
}

impl<K, V> std::ops::DerefMut for Fx<'_, K, V> {
    fn deref_mut(&mut self) -> &mut Effects<K, V> {
        &mut self.g.fx
    }
}

impl<K, V> Shared<K, V> {
    /// Its followers, held. Another thread's hold is waited for; this thread's own is a
    /// derivation reading its own cutoff's rows: a cycle no refresh could settle.
    fn hold(&self) -> Fx<'_, K, V> {
        let at = self as *const Self as usize;
        HOLDING.with(|h| {
            let mut h = h.borrow_mut();
            assert!(!h.contains(&at), "a cutoff's row read while that cutoff judged its keys");
            h.push(at);
        });
        Fx { g: lock(&self.inner), at }
    }
}

impl<K: Hash + Eq + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Shared<K, V> {
    /// The hashes of the keys due now, the logs read (`Effects::find_pending`) only when
    /// something was written since they last were.
    fn stale_set(&self) -> Arc<HashSet<u64, Ids>> {
        let mut g = self.hold();
        let at = writes();
        match &g.g.stale {
            Some((w, s)) if *w == at && super::skip_allowed() => s.clone(),
            _ => {
                g.find_pending();
                let s: Arc<HashSet<u64, Ids>> = Arc::new(g.pending_row_hashes().into_iter().collect());
                g.g.stale = Some((at, s.clone()));
                s
            }
        }
    }
}

impl<K: Hash + Eq + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Lazy for Shared<K, V> {
    fn stale(&self, key: Option<u64>) -> bool {
        let s = self.stale_set();
        match key {
            Some(h) => s.contains(&h),
            None => !s.is_empty(),
        }
    }

    fn stale_keys(&self) -> Vec<u64> {
        self.stale_set().iter().copied().collect()
    }

    fn row_holds(&self, key: Option<u64>) -> bool {
        let spans = lock(&self.spans);
        match key {
            Some(h) => spans.get(&h).is_none_or(|s| spans_hold(s)),
            None => spans.values().all(|s| spans_hold(s)),
        }
    }
}

impl<K: Hash + Eq + Ord + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Cutoff<K, V> {
    pub fn new(name: &'static str) -> Self {
        Self::of(Effects::new(name), Stamped::named(name), HashMap::default())
    }

    /// A cutoff of `fx` over `rows` and their `spans`, the rows' stamps linked to it (`Lazy`).
    fn of(fx: Effects<K, V>, rows: Stamped<K, V>, spans: HashMap<u64, Box<[Span]>, Ids>) -> Self {
        let fx = Arc::new(Shared { inner: Mutex::new(Inner { fx, stale: None }), spans: Mutex::new(spans) });
        let link: Arc<dyn Lazy> = fx.clone();
        lock(&rows.stamps.0).lazy = Some(Arc::downgrade(&link));
        Cutoff(Arc::new(Tables { fx, rows: Mutex::new(rows), quiet: Mutex::default(), asked: Mutex::default() }))
    }

    /// The same cutoff: its rows and followers shared (a committed view's, `Horizon`).
    pub fn share(&self) -> Self {
        Cutoff(self.0.clone())
    }

    /// Its followers, for a use that may change which keys are due.
    fn fx(&self) -> Fx<'_, K, V> {
        let mut g = self.fx.hold();
        g.g.stale = None;
        g
    }

    /// Adds the keys due now to `due`, for a view published now (`Horizon::publish`): a read
    /// there takes no row due at its publish.
    pub fn freeze(&self, due: &mut Due) {
        let set = self.fx.stale_set();
        let table = lock(&self.rows).stamps.0.clone();
        due.0.insert(Arc::as_ptr(&table) as usize, (table, set));
    }

    /// Derives again (by `f`, over all of `ctx`, which holds this cutoff at `me`) every key whose
    /// reads moved, writing the rows that changed: whether any did. Read by no memo; the writer
    /// alone. A failure leaves its key due and is returned once every other due key is derived.
    pub fn refresh_in<C, E>(ctx: &mut C, me: impl Fn(&C) -> &Self, f: impl Fn(&mut C, &K) -> Result<V, E>) -> Result<bool, E> {
        debug_assert!(reading().is_none(), "a read at a view refreshes no cutoff");
        let this = me(ctx);
        let asked = std::mem::take(&mut *lock(&this.asked));
        if !asked.is_empty() {
            let mut fx = this.fx();
            for k in asked {
                fx.want(k);
            }
        }
        let idle = this.fx().idle();
        if lock(&this.quiet).holds(idle) {
            return Ok(false);
        }
        let _u = Unrecorded::start();
        let from = Quiet::begin();
        let due = me(ctx).fx().due();
        let (mut moved, mut failed) = (false, None);
        for k in due {
            let checking = me(ctx).fx().checking(&k);
            if !checking && me(ctx).fx().holds_again(&k) {
                continue;
            }
            let mut run = || recorded_frame(|| f(ctx, &k));
            let (out, frame) = if checking { crate::costs::paused(run) } else { run() };
            let spans: Box<[Span]> = frame.spans.clone().into();
            let settled = me(ctx).fx().settled(&k, out, frame);
            match settled {
                Ok(m) => moved |= me(ctx).write_row(&k, m, spans),
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        lock(&me(ctx).quiet).ended(from, failed.is_none());
        failed.map_or(Ok(moved), Err)
    }

    /// Key `k` settled (`m`: its value, when it moved) over `spans`: its row and spans written,
    /// the row's stamp moved when its value or interval changed (`row_moves`). Whether it moved.
    fn write_row(&self, k: &K, m: Moved<V>, spans: Box<[Span]>) -> bool {
        let mut rows = lock(&self.rows);
        let mut all = lock(&self.fx.spans);
        let h = hash(k);
        let value = match m {
            Some((_, now)) => now,
            None => match rows.map.get(k) {
                Some(v) => v.clone(),
                None => return false,
            },
        };
        let old = all.get(&h).map(|s| &**s).unwrap_or_default();
        let interval = row_moves(old, &spans);
        let moved = match rows.map.get(k) == Some(&value) {
            false => {
                rows.insert(k.clone(), value);
                true
            }
            true if interval => {
                rows.replace(k.clone(), value);
                true
            }
            true => {
                if starts_later(old, &spans) {
                    lock(&rows.stamps.0).narrowed(h);
                }
                false
            }
        };
        match spans.is_empty() {
            true => all.remove(&h),
            false => all.insert(h, spans),
        };
        moved
    }

    /// Key `k`'s row after a writer's refresh that failed with `failed`.
    fn row<C, E>(ctx: &mut C, me: &impl Fn(&C) -> &Self, k: &K, failed: Option<E>) -> Result<V, E> {
        let row = me(ctx).row_of(k);
        match row {
            // a key just followed whose derivation failed has no row: its failure is the answer
            Some(v) if me(ctx).fx().settled_value(k) => Ok(v),
            _ => Err(failed.unwrap_or_else(|| unreachable!("a followed key settled without a row"))),
        }
    }

    /// The reads its rows' derivations hold (`Effects::reads_held`).
    pub fn reads_held(&self) -> usize {
        self.fx().reads_held()
    }

    /// Its rows' held reads per key, by container (`Effects::held_reads`).
    pub fn held_reads(&self) -> Vec<super::HeldReads> {
        self.fx().held_reads()
    }

    /// How many rows it holds (unstamped: for counts of what it keeps).
    pub fn rows_held(&self) -> usize {
        lock(&self.rows).map.len()
    }

    /// Whether `k` is followed (has a row or will at the next refresh).
    pub fn follows(&self, k: &K) -> bool {
        self.fx().wants(k)
    }

    /// Stops following `k`: its row goes (a reader of it moves), and a later `get_in` derives it
    /// anew.
    pub fn unfollow(&self, k: &K) {
        self.fx().unwant(k);
        let mut rows = lock(&self.rows);
        if rows.map.contains_key(k) {
            rows.remove(k);
        }
        lock(&self.fx.spans).remove(&hash(k));
    }

    /// Stops following every key with a row from `from` on while `within` holds (`unfollow`):
    /// those keys. O(those).
    pub fn unfollow_from(&self, from: &K, within: impl Fn(&K) -> bool) -> Vec<K> {
        let keys: Vec<K> = lock(&self.rows).map.range(from..).map(|(k, _)| k).take_while(|k| within(k)).cloned().collect();
        for k in &keys {
            self.unfollow(k);
        }
        keys
    }

    /// Key `k`'s row as it stands, read (a derivation's read of it holds while the row does, and
    /// over the times the row does): for a reader that cannot hold the context `get_in` takes,
    /// after a `get_in` of `k`. At a view, only a row valid there (`row_at`); none else.
    pub fn row_of(&self, k: &K) -> Option<V> {
        if let Some(view) = reading() {
            return self.row_at(k, &view);
        }
        let rows = lock(&self.rows);
        let row = rows.get(k).cloned();
        if let Some(s) = lock(&self.fx.spans).get(&hash(k)) {
            depend_spans(s);
        }
        row
    }

    /// Key `k`'s row, read, if valid at `view`: its stamp at most the view's, not due at the
    /// view's publish, and holding at this thread's judging time. O(1): no follower is asked.
    fn row_at(&self, k: &K, view: &Horizon) -> Option<V> {
        let rows = lock(&self.rows);
        let h = hash(k);
        if rows.stamps.stamp(k) > view.h || view.due.has(&rows.stamps.0, Some(h)) {
            return None;
        }
        let spans = lock(&self.fx.spans).get(&h).cloned().unwrap_or_default();
        if !spans_hold(&spans) {
            return None;
        }
        let row = rows.get(k).cloned()?;
        depend_spans(&spans);
        Some(row)
    }

    /// Key `k`'s value. The writer's is up to date (`refresh_in`, `k` followed from now on): a
    /// read of its row alone. A read at a view takes the row if valid there (`row_at`), else
    /// derives `k` itself and asks the writer to follow it.
    pub fn get_in<C, E>(ctx: &mut C, me: impl Fn(&C) -> &Self, k: &K, f: impl Fn(&mut C, &K) -> Result<V, E>) -> Result<V, E> {
        if reading().is_some() {
            if let Some(v) = me(ctx).row_of(k) {
                return Ok(v);
            }
            lock(&me(ctx).asked).insert(k.clone());
            return f(ctx, k);
        }
        me(ctx).fx().want(k.clone());
        let failed = Self::refresh_in(ctx, &me, &f).err();
        Self::row(ctx, &me, k, failed)
    }
}

impl<K, V> std::ops::Deref for Cutoff<K, V> {
    type Target = Tables<K, V>;
    fn deref(&self) -> &Tables<K, V> {
        &self.0
    }
}

impl<K: Hash + Eq + Ord + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Clone for Cutoff<K, V> {
    fn clone(&self) -> Self {
        let fx = self.fx.hold().clone();
        let spans = lock(&self.fx.spans).iter().map(|(h, s)| (*h, s.iter().map(Span::copied).collect())).collect();
        let c = Self::of(fx, Stamped::clone(&lock(&self.rows)), spans);
        *lock(&c.quiet) = *lock(&self.quiet);
        *lock(&c.asked) = lock(&self.asked).clone();
        c
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Clock, Memo, Stamped};
    use super::*;
    use std::cell::Cell;

    /// A key's input over 5, its value `at` a view if given (read live for the stamps).
    fn big((m, at): &mut (&Stamped<u8, u8>, Option<u8>), k: &u8) -> Result<bool, ()> {
        let live = *m.get(k).ok_or(())?;
        Ok(at.unwrap_or(live) > 5)
    }

    // notes/committed-views.md, Derived values at a view. A read at
    // a view takes no row due at its publish, though refreshed since to the same value with its
    // stamp unmoved: it derives the key itself, over the view's input.
    #[test]
    fn a_read_at_a_view_takes_no_row_due_there() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 10);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        assert_eq!(Cutoff::get_in(&mut (&m, None), |_| &c, &1, big), Ok(true));
        m.insert(1, 2);
        let mut due = Due::default();
        c.freeze(&mut due);
        let v = Horizon::publish(due);
        m.insert(1, 20);
        assert!(!Cutoff::refresh_in(&mut (&m, None), |_| &c, big).unwrap(), "the same value: the row stays");
        assert_eq!(v.read(|| Cutoff::get_in(&mut (&m, Some(2)), |_| &c, &1, big)), Ok(false), "due at the view: not its row");
        let newer = Horizon::publish(Due::default());
        assert_eq!(newer.read(|| Cutoff::get_in(&mut (&m, Some(0)), |_| &c, &1, |_, _| Err(()))), Ok(true), "a newer view takes it");
        // a key no row answers is the writer's to follow
        m.insert(2, 9);
        assert_eq!(newer.read(|| Cutoff::get_in(&mut (&m, Some(9)), |_| &c, &2, big)), Ok(true));
        assert!(!c.follows(&2), "a read follows nothing");
        Cutoff::refresh_in(&mut (&m, None), |_| &c, big).unwrap();
        assert!(c.follows(&2) && c.rows_held() == 2, "the writer's next refresh does");
    }

    // notes/committed-views.md, Derived values at a view. A row
    // refreshed after a view to the same value over a later end moves its stamp: a read at the
    // view judging past the view's end does not take it.
    #[test]
    fn a_read_at_a_view_takes_no_row_whose_end_moved_after_it() {
        let mut clock = Clock::default();
        clock.set(100);
        let mut m: Stamped<u8, u64> = Stamped::default();
        m.insert(1, 200);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let alive = |(m, clock, at): &mut (&Stamped<u8, u64>, &Clock, Option<u64>), k: &u8| -> Result<bool, ()> {
            let live = *m.get(k).ok_or(())?;
            let end = at.unwrap_or(live);
            Ok(clock.at(|now| (now < end, Some(end))))
        };
        assert_eq!(Cutoff::get_in(&mut (&m, &clock, None), |_| &c, &1, alive), Ok(true));
        let v = Horizon::publish(Due::default());
        m.insert(1, 300);
        assert!(Cutoff::refresh_in(&mut (&m, &clock, None), |_| &c, alive).unwrap(), "a later end writes the row");
        let _j = clock.judging(250);
        assert_eq!(v.read(|| Cutoff::get_in(&mut (&m, &clock, Some(200)), |_| &c, &1, alive)), Ok(false), "past the view's end");
    }

    // notes/committed-views.md, Concurrency. Another thread's hold
    // of a cutoff's followers is waited for, not taken as a cycle; this thread's own is one.
    #[test]
    fn another_threads_hold_of_a_cutoff_is_waited_for() {
        let c: Arc<Cutoff<u8, bool>> = Arc::new(Cutoff::new("test cutoff"));
        let gate = Arc::new(std::sync::Barrier::new(2));
        let held = c.fx();
        let (c2, g2) = (c.clone(), gate.clone());
        let other = std::thread::spawn(move || {
            g2.wait();
            c2.fx.stale_keys()
        });
        gate.wait();
        // the other thread reaches the lock while this one holds it
        std::thread::sleep(std::time::Duration::from_millis(20));
        drop(held);
        assert!(other.join().is_ok(), "the other thread waited");
        let _held = c.fx();
        let cycle = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| c.fx.stale_keys()));
        assert!(cycle.is_err(), "this thread's own hold: a cycle");
    }

    // notes/engine.md, Per-key rows. A row refreshed to the
    // same value whose interval only starts later narrows in place: its readers keep their
    // answers; set back before the new start, a follower over it is due (one that judged nothing
    // while the clock stood ahead too) and a memo over it derives again.
    #[test]
    fn a_row_refreshed_to_a_later_start_narrows_in_place() {
        let mut clock = Clock::default();
        clock.set(100);
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 10);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let from_now = |(m, clock): &mut (&Stamped<u8, u8>, &Clock), k: &u8| -> Result<bool, ()> {
            clock.until(None);
            Ok(*m.get(k).ok_or(())? > 5)
        };
        let row = |m: &Stamped<u8, u8>, clock: &Clock| Cutoff::get_in(&mut (m, clock), |_| &c, &1, from_now).unwrap();
        let memo: Memo<u8, bool> = Memo::new("test later start");
        let runs = Cell::new(0);
        let ask = |m: &Stamped<u8, u8>, clock: &Clock| {
            memo.get(&1, || {
                runs.set(runs.get() + 1);
                row(m, clock)
            })
        };
        let mut e: Effects<u8, bool> = Effects::new("test follower");
        e.want(1);
        e.due();
        e.settle(&1, || row(&m, &clock));
        let mut f: Effects<u8, bool> = Effects::new("test follower away");
        f.want(1);
        f.due();
        f.settle(&1, || row(&m, &clock));
        clock.set(110);
        assert!(f.due().is_empty());
        assert!(ask(&m, &clock));
        clock.set(150);
        m.insert(1, 11);
        assert!(!Cutoff::refresh_in(&mut (&m, &clock), |_| &c, from_now).unwrap(), "a later start writes nothing");
        assert!(e.due().is_empty(), "the follower holds");
        runs.set(0);
        assert!(ask(&m, &clock));
        assert_eq!(runs.get(), 0, "the reader holds");
        clock.set(120);
        assert_eq!(e.due(), [1], "set back before the row's start: the follower is due");
        assert_eq!(f.due(), [1], "past its last due, before the start narrowed to while it judged nothing");
        assert!(ask(&m, &clock));
        assert_eq!(runs.get(), 1, "before the row's start: the reader derives again");
    }

    // notes/engine.md, Per-key rows. A narrowing checks the followers of the row it narrowed
    // alone: after a set-back below an older narrowing's start, a row narrowed again makes the
    // same candidates at n and 10n keys followed.
    #[test]
    fn a_narrowing_checks_its_rows_readers_alone() {
        let candidates = |n: u8| {
            let mut clock = Clock::default();
            clock.set(100);
            let mut m: Stamped<u8, u8> = Stamped::default();
            (0..n).for_each(|k| { m.insert(k, 10); });
            let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
            let from_now = |(m, clock): &mut (&Stamped<u8, u8>, &Clock), k: &u8| -> Result<bool, ()> {
                clock.until(None);
                Ok(*m.get(k).ok_or(())? > 5)
            };
            let row = |m: &Stamped<u8, u8>, clock: &Clock, k: u8| Cutoff::get_in(&mut (m, clock), |_| &c, &k, from_now).unwrap();
            let mut e: Effects<u8, bool> = Effects::new("test follower");
            (0..n).for_each(|k| e.want(k));
            e.due();
            (0..n).for_each(|k| { e.settle(&k, || row(&m, &clock, k)); });
            clock.set(150);
            m.insert(0, 11);
            assert!(!Cutoff::refresh_in(&mut (&m, &clock), |_| &c, from_now).unwrap(), "row 0 narrows to 150");
            assert!(e.due().is_empty());
            clock.set(120);
            assert_eq!(e.due(), [0], "set back before row 0's start");
            e.settle(&0, || row(&m, &clock, 0));
            m.insert(1, 11);
            assert!(!Cutoff::refresh_in(&mut (&m, &clock), |_| &c, from_now).unwrap(), "row 1 narrows to 120");
            crate::costs::take();
            assert!(e.due().is_empty());
            crate::costs::take().iter().filter(|x| x.0 == "effects: candidates").map(|x| x.2).sum::<u64>()
        };
        let few = candidates(4);
        assert_eq!(few, candidates(40), "candidates");
    }

    // notes/engine.md, Per-key rows. A prune of a cutoff's removed rows in the same log moves
    // absent keys alone: a follower of a present row narrowed past the judging time, and of an
    // absent row whose key the cutoff follows since and has not derived, is due beside it.
    #[test]
    fn a_rows_prune_hides_no_narrowed_or_stale_row() {
        let mut clock = Clock::default();
        clock.set(100);
        let mut m: Stamped<u8, u8> = Stamped::default();
        (0..=66).for_each(|k| { m.insert(k, 10); });
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let from_now = |(m, clock): &mut (&Stamped<u8, u8>, &Clock), k: &u8| -> Result<bool, ()> {
            clock.until(None);
            Ok(*m.get(k).ok_or(())? > 5)
        };
        let row = |m: &Stamped<u8, u8>, clock: &Clock, k: u8| Cutoff::get_in(&mut (m, clock), |_| &c, &k, from_now).unwrap_or(false);
        (1..=66).for_each(|k| { row(&m, &clock, k); });
        let mut e: Effects<u8, bool> = Effects::new("test follower");
        e.want(0);
        e.want(99);
        e.due();
        e.settle(&0, || row(&m, &clock, 0));
        // no row, and not followed by the cutoff
        e.settle(&99, || c.row_of(&99).unwrap_or(false));
        clock.set(150);
        m.insert(0, 11);
        assert!(!Cutoff::refresh_in(&mut (&m, &clock), |_| &c, from_now).unwrap(), "row 0 narrows to 150");
        // followed now, its derivation failing: still no row, and stale
        assert!(!row(&m, &clock, 99));
        // more removals than rows kept: the removal stamps are pruned into their buckets
        (1..=66).for_each(|k| c.unfollow(&k));
        clock.set(120);
        assert_eq!(e.due(), [0, 99], "row 0 starts after the judging time; row 99 is stale");
    }

    // notes/engine.md, Derived values. A reader of a key moves only when
    // that key's value does, not when what it read moved to the same value; a failed derivation
    // is the answer and is tried again.
    #[test]
    fn readers_move_only_with_their_key() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 10);
        m.insert(2, 10);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let big = |m: &Stamped<u8, u8>, k: &u8| -> Result<bool, ()> { m.get(k).map(|v| *v > 5).ok_or(()) };
        let mut e: Effects<u8, bool> = Effects::new("test reader");
        e.want(1);
        e.want(2);
        for k in e.due() {
            e.settle(&k, || Cutoff::get_in(&mut &m, |_| &c, &k, |m, k| big(m, k)).unwrap());
        }
        m.insert(1, 20);
        assert!(!Cutoff::refresh_in(&mut &m, |_| &c, |m, k| big(m, k)).unwrap(), "no row moved");
        assert!(e.due().is_empty(), "the rows stayed");
        m.insert(1, 2);
        assert!(Cutoff::refresh_in(&mut &m, |_| &c, |m, k| big(m, k)).unwrap());
        assert_eq!(e.due(), [1], "key 1's row moved, key 2's did not");
        assert_eq!(Cutoff::get_in(&mut &m, |_| &c, &3, |m, k| big(m, k)), Err(()), "no input: the failure");
        m.insert(3, 9);
        assert_eq!(Cutoff::get_in(&mut &m, |_| &c, &3, |m, k| big(m, k)), Ok(true), "tried again");
    }

    // notes/engine.md, Per-key rows. No reader holds over a row not yet
    // refreshed: a memo hit and an `Effects` key that read a row whose inputs moved count it
    // moved (the rerun's read refreshes it); a refresh before they are checked keeps the cutoff,
    // a row derived again to the same value moving neither.
    #[test]
    fn no_reader_holds_over_a_row_not_refreshed() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 10);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let big = |m: &Stamped<u8, u8>, k: &u8| -> Result<bool, ()> { m.get(k).map(|v| *v > 5).ok_or(()) };
        let row = |m: &Stamped<u8, u8>| Cutoff::get_in(&mut &*m, |_| &c, &1, |m, k| big(m, k)).unwrap();
        let memo: Memo<u8, bool> = Memo::new("test reader memo");
        let runs = Cell::new(0);
        let ask = |m: &Stamped<u8, u8>| {
            memo.get(&1, || {
                runs.set(runs.get() + 1);
                row(m)
            })
        };
        let mut e: Effects<u8, bool> = Effects::new("test reader");
        e.want(1);
        e.due();
        e.settle(&1, || row(&m));
        assert!(ask(&m));
        m.insert(1, 2);
        assert_eq!(e.due(), [1], "an Effects key over the row not refreshed is due");
        assert!(!ask(&m), "a memo over the row not refreshed runs again");
        assert_eq!(e.settle(&1, || row(&m)), Some((Some(true), false)));
        m.insert(1, 3);
        assert!(!Cutoff::refresh_in(&mut &m, |_| &c, |m, k| big(m, k)).unwrap(), "the same value");
        assert!(e.due().is_empty(), "refreshed first: the cutoff holds");
        runs.set(0);
        assert!(!ask(&m));
        assert_eq!(runs.get(), 0, "refreshed first: a hit");
        // two readers given over a row not refreshed: the first one's read refreshes it to the
        // same value, so the second keeps its value unrun
        e.want(2);
        e.due();
        e.settle(&2, || row(&m));
        m.insert(1, 4);
        assert_eq!(e.due(), [1, 2]);
        assert_eq!(e.settle(&1, || row(&m)), None);
        assert_eq!(e.settle(&2, || unreachable!("its read holds again")), None);
        assert!(e.due().is_empty());
        // unfollowed, its row goes: a reader moves, as nothing keeps the row up to date
        assert!(!ask(&m));
        c.unfollow(&1);
        m.insert(1, 9);
        assert!(ask(&m), "unfollowed: read anew");
        assert!(c.follows(&1), "and followed again");
    }

    // notes/committed-views.md, Derived values at a view. A row
    // holds over the times its derivation does, and its readers with it: past its end they
    // derive again with nothing written, and refreshed to the same value with an earlier end it
    // moves them, so none answers past that end.
    #[test]
    fn a_row_refreshed_to_an_earlier_end_moves_its_readers() {
        let mut clock = Clock::default();
        clock.set(100);
        let mut m: Stamped<u8, u64> = Stamped::default();
        m.insert(1, 200);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let alive = |(m, clock): &mut (&Stamped<u8, u64>, &Clock), k: &u8| -> Result<bool, ()> {
            let end = *m.get(k).ok_or(())?;
            Ok(clock.at(|now| (now < end, Some(end))))
        };
        let memo: Memo<u8, bool> = Memo::new("test reader memo");
        let ask = |m: &Stamped<u8, u64>, clock: &Clock| memo.get(&1, || Cutoff::get_in(&mut (m, clock), |_| &c, &1, alive).unwrap());
        assert!(ask(&m, &clock));
        m.insert(1, 150);
        assert!(Cutoff::refresh_in(&mut (&m, &clock), |_| &c, alive).unwrap(), "the same value to an earlier end: the row moves");
        clock.set(160);
        assert!(!ask(&m, &clock), "past the new end");
        // nothing written: the reader holds no further than the row
        m.insert(2, 300);
        let other = |m: &Stamped<u8, u64>, clock: &Clock| memo.get(&2, || Cutoff::get_in(&mut (m, clock), |_| &c, &2, alive).unwrap());
        assert!(other(&m, &clock));
        clock.set(300);
        assert!(!other(&m, &clock), "past the row's end, with no write");
    }

    // A refresh at its fixed point (`Quiet`) returns at once, yet a key
    // wanted since is derived, and a write moves the rows again.
    #[test]
    fn a_quiet_cutoff_derives_what_came_since() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 10);
        m.insert(2, 1);
        let c: Cutoff<u8, bool> = Cutoff::new("test cutoff");
        let big = |m: &Stamped<u8, u8>, k: &u8| -> Result<bool, ()> { m.get(k).map(|v| *v > 5).ok_or(()) };
        assert_eq!(Cutoff::get_in(&mut &m, |_| &c, &1, |m, k| big(m, k)), Ok(true));
        for _ in 0..2 {
            assert!(!Cutoff::refresh_in(&mut &m, |_| &c, |m, k| big(m, k)).unwrap());
        }
        assert_eq!(Cutoff::get_in(&mut &m, |_| &c, &2, |m, k| big(m, k)), Ok(false), "wanted since: derived");
        m.insert(1, 2);
        assert!(Cutoff::refresh_in(&mut &m, |_| &c, |m, k| big(m, k)).unwrap(), "written since: derived again");
        assert_eq!(Cutoff::get_in(&mut &m, |_| &c, &1, |m, k| big(m, k)), Ok(false));
    }
}
