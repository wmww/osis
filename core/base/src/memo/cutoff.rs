//! Early cutoff per key (`Cutoff`): a value derived per key whose readers move only when it
//! does, not when what it read moved to the same value.

use super::{Effects, Ids, Lazy, Quiet, Stamped, Unrecorded, depend_spans, lock, recorded_frame, writes};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard};

/// One derivation per key, kept as a stamped row (`Stamped`) and derived again (`Effects`) when
/// what it read moved: a reader of a key depends on its row alone, so a key whose inputs move
/// often to the same answer (a thing's whole timeline, read for one yes or no) moves none of its
/// readers. A key is followed from its first `get_in` on. Brought up to date at each `get_in`
/// (every key due, not only the one asked) and `refresh_in`. No reader holds over a row not yet
/// brought up to date: the rows' stamps are linked to the cutoff (`Lazy`), so a read of a row
/// whose key is due here counts as moved however the reader is checked, and its rerun's
/// `get_in` refreshes it. A refresh before the readers are checked (an `Effects` owner's `due`:
/// sync's modules, through `Engine::follow`) only keeps the cutoff: a row that moved to the same
/// value moves none of them. A row holds over the times its derivation does (`Clock`): a read
/// of it holds over them too, and a refresh to the same value over another end writes the row
/// (`spans_moved`).
pub struct Cutoff<K, V> {
    fx: Arc<Shared<K, V>>,
    rows: RefCell<Stamped<K, V>>,
    /// The refresh's fixed point.
    quiet: Cell<Quiet>,
}

/// A cutoff's followers, shared with its rows' stamps (`Lazy`).
struct Shared<K, V>(Mutex<Inner<K, V>>);

struct Inner<K, V> {
    fx: Effects<K, V>,
    /// `writes` when the keys due were last found, and their hashes (`Lazy::stale`); `None`:
    /// since a use of `fx` that may have changed them.
    stale: Option<(u64, HashSet<u64, Ids>)>,
}

/// `Cutoff`'s hold of its followers (`Cutoff::fx`).
struct Fx<'a, K, V>(MutexGuard<'a, Inner<K, V>>);

impl<K, V> std::ops::Deref for Fx<'_, K, V> {
    type Target = Effects<K, V>;
    fn deref(&self) -> &Effects<K, V> {
        &self.0.fx
    }
}

impl<K, V> std::ops::DerefMut for Fx<'_, K, V> {
    fn deref_mut(&mut self) -> &mut Effects<K, V> {
        &mut self.0.fx
    }
}

impl<K: Hash + Eq + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Shared<K, V> {
    /// `f` of the hashes of the keys due now, the logs read (`Effects::find_pending`) only when
    /// something was written since they last were.
    fn with_stale<T>(&self, f: impl FnOnce(&HashSet<u64, Ids>) -> T) -> T {
        let mut g = match self.0.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
            // a derivation reading its own cutoff's rows: a cycle no refresh could settle
            Err(std::sync::TryLockError::WouldBlock) => unreachable!("a cutoff's row read while that cutoff judged its keys"),
        };
        let at = writes();
        if g.stale.as_ref().is_none_or(|(w, _)| *w != at) || !super::skip_allowed() {
            g.fx.find_pending();
            let hashes = g.fx.pending_row_hashes().into_iter().collect();
            g.stale = Some((at, hashes));
        }
        match &g.stale {
            Some((_, s)) => f(s),
            None => f(&HashSet::default()),
        }
    }
}

impl<K: Hash + Eq + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Lazy for Shared<K, V> {
    fn stale(&self, key: Option<u64>) -> bool {
        self.with_stale(|s| match key {
            Some(h) => s.contains(&h),
            None => !s.is_empty(),
        })
    }

    fn stale_keys(&self) -> Vec<u64> {
        self.with_stale(|s| s.iter().copied().collect())
    }
}

impl<K: Hash + Eq + Ord + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Cutoff<K, V> {
    pub fn new(name: &'static str) -> Self {
        Self::of(Effects::new(name), Stamped::named(name))
    }

    /// A cutoff of `fx` over `rows`, the rows' stamps linked to it (`Lazy`).
    fn of(fx: Effects<K, V>, rows: Stamped<K, V>) -> Self {
        let fx = Arc::new(Shared(Mutex::new(Inner { fx, stale: None })));
        let link: Arc<dyn Lazy> = fx.clone();
        lock(&rows.stamps.0).lazy = Some(Arc::downgrade(&link));
        Cutoff { fx, rows: RefCell::new(rows), quiet: Cell::default() }
    }

    /// Its followers, for a use that may change which keys are due.
    fn fx(&self) -> Fx<'_, K, V> {
        let mut g = lock(&self.fx.0);
        g.stale = None;
        Fx(g)
    }

    /// Derives again (by `f`, over all of `ctx`, which holds this cutoff at `me`) every key whose
    /// reads moved, writing the rows that changed: whether any did. Read by no memo. A failure
    /// leaves its key due and is returned once every other due key is derived.
    pub fn refresh_in<C, E>(ctx: &mut C, me: impl Fn(&C) -> &Self, f: impl Fn(&mut C, &K) -> Result<V, E>) -> Result<bool, E> {
        let this = me(ctx);
        if this.quiet.get().holds(this.fx().idle()) {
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
            let settled = me(ctx).fx().settled_spans(&k, out, frame);
            match settled {
                Ok((Some((_, now)), _)) => {
                    me(ctx).rows.borrow_mut().insert(k, now);
                    moved = true;
                }
                Ok((None, true)) => {
                    let mut rows = me(ctx).rows.borrow_mut();
                    if let Some(v) = rows.map.get(&k).cloned() {
                        rows.replace(k, v);
                        moved = true;
                    }
                }
                Ok((None, false)) => {}
                Err(e) => failed = failed.or(Some(e)),
            }
        }
        let mut quiet = me(ctx).quiet.get();
        quiet.ended(from, failed.is_none());
        me(ctx).quiet.set(quiet);
        failed.map_or(Ok(moved), Err)
    }

    /// Key `k`'s row after a refresh that failed with `failed`.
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
        self.rows.borrow().map.len()
    }

    /// Whether `k` is followed (has a row or will at the next refresh).
    pub fn follows(&self, k: &K) -> bool {
        self.fx().wants(k)
    }

    /// Stops following `k`: its row goes (a reader of it moves), and a later `get_in` derives it
    /// anew.
    pub fn unfollow(&self, k: &K) {
        self.fx().unwant(k);
        if super::unrecorded(|| self.rows.borrow().get(k).is_some()) {
            self.rows.borrow_mut().remove(k);
        }
    }

    /// Stops following every key with a row from `from` on while `within` holds (`unfollow`):
    /// those keys. O(those).
    pub fn unfollow_from(&self, from: &K, within: impl Fn(&K) -> bool) -> Vec<K> {
        let keys: Vec<K> = self.rows.borrow().map.range(from..).map(|(k, _)| k).take_while(|k| within(k)).cloned().collect();
        for k in &keys {
            self.unfollow(k);
        }
        keys
    }

    /// Key `k`'s row as it stands, read (a derivation's read of it holds while the row does, and
    /// over the times the row does): for a reader that cannot hold the context `get_in` takes,
    /// after a `get_in` of `k`.
    pub fn row_of(&self, k: &K) -> Option<V> {
        let row = self.rows.borrow().get(k).cloned();
        depend_spans(&lock(&self.fx.0).fx.spans_of(k));
        row
    }

    /// Key `k`'s value, up to date (`refresh_in`, `k` followed from now on): a read of its row
    /// alone.
    pub fn get_in<C, E>(ctx: &mut C, me: impl Fn(&C) -> &Self, k: &K, f: impl Fn(&mut C, &K) -> Result<V, E>) -> Result<V, E> {
        me(ctx).fx().want(k.clone());
        let failed = Self::refresh_in(ctx, &me, &f).err();
        Self::row(ctx, &me, k, failed)
    }
}

impl<K: Hash + Eq + Ord + Clone + std::fmt::Debug + Send + 'static, V: Clone + PartialEq + std::fmt::Debug + Send + 'static> Clone for Cutoff<K, V> {
    fn clone(&self) -> Self {
        let fx = lock(&self.fx.0).fx.clone();
        let c = Self::of(fx, Stamped::clone(&self.rows.borrow()));
        c.quiet.set(self.quiet.get());
        c
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Clock, Memo, Stamped};
    use super::*;
    use std::cell::Cell;

    // spec: none (internal: notes/engine.md, Derived values). A reader of a key moves only when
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

    // spec: none (internal: notes/engine.md, Per-key rows). No reader holds over a row not yet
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
    }

    // spec: none (internal: notes/snapshot-reads-design.md, Derived values at a view). A row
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

    // spec: none (internal): a refresh at its fixed point (`Quiet`) returns at once, yet a key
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
