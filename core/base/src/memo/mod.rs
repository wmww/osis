//! Derived values that depend on exactly what they read (notes/engine.md, Derived values).
//!
//! Every mutable fact a derivation may read sits in a container that stamps its changes
//! (`Stamps`: the store's rows (osis-store), the engine's indexes, held set, timelines
//! and blob holds, `Stamped` maps). A read through such a container while a
//! `Memo` computes records the stamp it saw; the memo's answer holds while every stamp it saw is
//! the current one. So a memo has no key to pick and no invalidation to call: a write anywhere
//! reaches exactly the memos that read what it changed. A container's `Deref` counts as a read of
//! the whole container (any change of it moves the memo), `get` and `contains` as a read of one
//! key, a scan as a read of a prefix (`Stamps::read_prefix`).
//!
//! Time is read through a `Clock`, never stamped: a derivation keeps the interval of times its
//! answer holds over, and a hit needs the time this thread judges at inside it.
//!
//! What a memo's function reads elsewhere (a field in no such container) must be immutable;
//! debug builds compare a hit with a fresh run to find a read that was missed (`Checks`).
//!
//! `Effects` turns the same reads into work in proportion to change: it follows keys whose
//! values an owner acts on and gives those whose reads were written since, from each container's
//! log of its writes; `Feed` is a reader's cursor over the keys a container added (`effects`).

use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use crate::hash::Ids;
use std::hash::{Hash, Hasher};
use std::ops::Deref;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};

mod cutoff;
mod effects;
mod verdicts;
#[cfg(test)]
mod view_sim;
pub use cutoff::{Cutoff, Tables as CutoffTables};
pub use effects::{Effects, Feed, HeldReads, Removals};
pub use verdicts::Verdicts;

/// Keys without a stamp of their own share one per bucket of their hash (`Table::absent`).
/// Performance switch: at 1 every pruning moves what read any key without a stamp; at infinity
/// each would keep one, which stamps never written cannot (nothing names them).
const ABSENT_BUCKETS: usize = 64;

/// The change stamps of one container: one per key with a stamp of its own, one per bucket of
/// the other keys, one for the whole; and, while a reader holds a mark on it (`Effects`, `Feed`),
/// a log of its changes since the oldest mark.
#[derive(Clone, Debug)]
struct Table {
    /// The latest stamp it gave (`STAMPS`), so none is given twice and the log is ordered by
    /// it. Never goes back.
    seq: u64,
    /// The whole container's stamp: `seq` at its last change, or what an undone `Undoable`
    /// stretch restored it to. Equal at two times, every stamp of the container is.
    ver: u64,
    /// Per bucket of key hashes, the stamp of every key of the bucket without one of its own: a
    /// key never written since the stamps were (absent, or present from before: an open, a
    /// `wrote_all`), or one whose removal stamp was pruned (`prune`), which moves its bucket.
    absent: [u64; ABSENT_BUCKETS],
    /// `ver` at the last write or removal of each key, by the key's hash, and at the last write
    /// under each prefix read (`Stamps::read_prefix`). Two keys sharing a hash share a stamp: a
    /// write of one moves what read the other, never the reverse of that. A removed key keeps
    /// its stamp, so a removal moves what read that key alone.
    keys: HashMap<u64, u64, Ids>,
    /// The keys of `keys` stamped by a removal. Bounded by the keys stamped otherwise (at least
    /// `ABSENT_BUCKETS`): past that they are pruned into their buckets (`prune`), so the stamps
    /// stay proportional to what the container holds, whatever it removed.
    removed: std::collections::HashSet<u64, Ids>,
    /// The prefixes read (`read_prefix`), by length: a byte key's write (`wrote_bytes`) stamps
    /// each of them it starts with.
    prefixes: BTreeMap<usize, std::collections::HashSet<u64>>,
    /// Each change after the oldest mark, with the `ver` it moved to (in order): kept only while
    /// a mark is held, so a container nobody follows logs nothing.
    log: std::collections::VecDeque<(u64, Logged)>,
    /// The readers' marks (`ver` up to which each read the log), counted.
    marks: BTreeMap<u64, usize>,
    /// What the container is, for diagnostics (`Effects` counts what made a key due by it):
    /// its name, else where its stamps were made.
    name: Option<&'static str>,
    born: &'static std::panic::Location<'static>,
    /// Every write of it inside an `Undoable` stretch is undone if the stretch is (`Stamps::undoable`).
    undoable: bool,
    /// Its container is put back whole by value when a stretch is undone (`Stamps::restored`).
    restored: bool,
    /// The cutoff whose rows these stamps are (`Lazy`), whose keys it reports stale.
    lazy: Option<Weak<dyn Lazy>>,
    /// The place in the fixed order of verdict tables of the one whose acts alone write the
    /// container (`Stamps::stratum`; `None`: facts, which any table reads).
    stratum: Option<u8>,
}

/// The rows of a `Cutoff`, whose stamps move only when it is refreshed: a read of a row holds
/// only while the row's key is not due there (its derivation's reads unmoved), so no reader
/// holds over a row not yet refreshed, however it is checked (`Dep::holds`, a memo hit,
/// `Effects::due`).
trait Lazy: Send + Sync {
    /// Whether the row of hash `key` (`None`: any row) may be stale: its key due.
    fn stale(&self, key: Option<u64>) -> bool;
    /// The hashes of the rows that may be stale.
    fn stale_keys(&self) -> Vec<u64>;
    /// Whether the time this thread judges at is inside the interval the row of hash `key`
    /// holds over now (`None`: every row's): a refresh to the same value that only starts later
    /// narrows it in place, writing nothing (`Cutoff::refresh_in`).
    fn row_holds(&self, key: Option<u64>) -> bool;
}

/// The cutoff table `t`'s stamps lag, if any (`Lazy`).
fn lazy_of(t: &Arc<Mutex<Table>>) -> Option<Arc<dyn Lazy>> {
    lock(t).lazy.as_ref().and_then(Weak::upgrade)
}

/// One change in a `Table`'s log.
#[derive(Clone)]
enum Logged {
    /// A key written or removed (`present`), by hash; the key itself when it was added through
    /// `Stamps::wrote_added` (`Feed`) or removed through `Stamps::wrote_removed` (`Removals`).
    Key { h: u64, present: bool, added: Option<Arc<dyn std::any::Any + Send + Sync>> },
    /// Key `h`'s removal stamp was pruned (`Table::prune`): its bucket moved.
    Bucket(u64),
    /// The container changed but no key's value (`Stamps::moved`).
    Whole,
    /// The container changed in a way no key names (`Stamps::wrote_all`, a drop).
    All,
    /// Key `h`'s cutoff row narrowed its start in place, its stamp unmoved (`Cutoff::write_row`):
    /// a follower that read it checks its interval again.
    Narrowed(u64),
}

impl std::fmt::Debug for Logged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Logged::Key { h, present, added } => write!(f, "Key({h:x}, {present}, {})", added.is_some()),
            Logged::Bucket(h) => write!(f, "Bucket({h:x})"),
            Logged::Whole => write!(f, "Whole"),
            Logged::All => write!(f, "All"),
            Logged::Narrowed(h) => write!(f, "Narrowed({h:x})"),
        }
    }
}

impl Default for Table {
    #[track_caller]
    fn default() -> Table {
        Table { seq: 0, ver: 0, absent: [0; ABSENT_BUCKETS], keys: HashMap::default(), removed: Default::default(), prefixes: BTreeMap::new(), log: Default::default(), marks: BTreeMap::new(), name: None, born: std::panic::Location::caller(), undoable: false, restored: false, lazy: None, stratum: None }
    }
}

impl Table {
    fn stamp(&self, key: Option<u64>) -> u64 {
        match key {
            None => self.ver,
            Some(h) => self.keys.get(&h).copied().unwrap_or_else(|| self.absent.get(bucket(h)).copied().unwrap_or(0)),
        }
    }

    /// A change: the next stamp of the process, now the whole container's.
    fn tick(&mut self) -> u64 {
        self.seq = STAMPS.fetch_add(1, Ordering::AcqRel) + 1;
        self.ver = self.seq;
        self.seq
    }

    /// Key `h` written or removed; `added`: the key, for a `Feed`, when it was absent before.
    /// Whether the removal stamps are due a prune (`prune`).
    fn wrote(&mut self, h: u64, present: bool, added: Option<Arc<dyn std::any::Any + Send + Sync>>) -> bool {
        let v = self.tick();
        self.log(Logged::Key { h, present, added });
        self.keys.insert(h, v);
        if present {
            self.removed.remove(&h);
            false
        } else {
            self.removed.insert(h) && self.removed.len() > (self.keys.len() - self.removed.len()).max(ABSENT_BUCKETS)
        }
    }

    /// Drops every removal stamp: each key falls back to its bucket's stamp, moved to now, so
    /// what read it (or any key of the bucket without a stamp) moves. Amortized over the
    /// removals since the last prune, as many as the keys stamped otherwise.
    fn prune(&mut self) {
        let v = self.tick();
        for h in std::mem::take(&mut self.removed) {
            self.keys.remove(&h);
            if let Some(a) = self.absent.get_mut(bucket(h)) {
                *a = v;
            }
            self.log(Logged::Bucket(h));
        }
    }

    /// Key `h`'s cutoff row narrowed in place: logged for followers, no stamp moved.
    fn narrowed(&mut self, h: u64) {
        self.seq = STAMPS.fetch_add(1, Ordering::AcqRel) + 1;
        self.log(Logged::Narrowed(h));
    }

    /// Logs change `e` at `ver`, while some reader holds a mark; counts it in `writes`.
    fn log(&mut self, e: Logged) {
        WRITES.fetch_add(1, Ordering::Relaxed);
        // a debug check's writes owe the measured code no follow
        if !crate::costs::pausing() {
            WRITES_HERE.set(WRITES_HERE.get() + 1);
            #[cfg(debug_assertions)]
            crate::trace::caller(|| {
                let what = match &e {
                    Logged::Key { h, present, .. } => format!("key {h:x}{}", if *present { "" } else { " removed" }),
                    Logged::Bucket(h) => format!("bucket of {h:x}"),
                    Logged::Whole => "whole".to_string(),
                    Logged::All => "all".to_string(),
                    Logged::Narrowed(h) => format!("narrowed {h:x}"),
                };
                format!("stamp write {} {what}", self.cause(false))
            });
        }
        if !self.marks.is_empty() {
            self.log.push_back((self.seq, e));
        }
    }

    /// A reader's mark at `at` (a `seq`): the log keeps every change after it.
    fn mark(&mut self, at: u64) {
        *self.marks.entry(at).or_default() += 1;
    }

    /// Drops a reader's mark at `at`, and the log no mark needs any more.
    fn unmark(&mut self, at: u64) {
        if let std::collections::btree_map::Entry::Occupied(mut e) = self.marks.entry(at) {
            *e.get_mut() -= 1;
            if *e.get() == 0 {
                e.remove();
            }
        }
        let oldest = self.marks.keys().next().copied().unwrap_or(u64::MAX);
        while self.log.front().is_some_and(|(v, _)| *v <= oldest) {
            self.log.pop_front();
        }
    }

    /// The name a read of the container is counted under (`Effects` causes): its name, else where
    /// its stamps were made; `(whole)` for a read of all of it. Each label is made once.
    fn cause(&self, whole: bool) -> &'static str {
        type Labels = HashMap<(Option<&'static str>, usize, bool), &'static str>;
        thread_local! {
            static LABELS: RefCell<Labels> = RefCell::default();
        }
        let id = (self.name, self.born as *const _ as usize, whole);
        LABELS.with(|l| {
            *l.borrow_mut().entry(id).or_insert_with(|| {
                let name = self.name.map(str::to_string).unwrap_or_else(|| format!("{}:{}", self.born.file(), self.born.line()));
                Box::leak(if whole { format!("{name} (whole)") } else { name }.into_boxed_str())
            })
        })
    }

    /// The changes after `at`, and the mark moved from `at` to now.
    fn read_log(&mut self, at: &mut u64) -> Vec<Logged> {
        if *at == self.seq {
            return Vec::new();
        }
        let start = self.log.partition_point(|(v, _)| *v <= *at);
        let out = self.log.iter().skip(start).map(|(_, e)| e.clone()).collect();
        let now = self.seq;
        self.mark(now);
        self.unmark(*at);
        *at = now;
        out
    }
}

/// The process's one stamp sequence: every container's stamps come from it, so stamps of
/// different containers compare, and a view's horizon (`Horizon`) is a point in it.
static STAMPS: AtomicU64 = AtomicU64::new(0);

fn bucket(h: u64) -> usize {
    (h % ABSENT_BUCKETS as u64) as usize
}

fn lock<T>(t: &Mutex<T>) -> MutexGuard<'_, T> {
    t.lock().unwrap_or_else(|e| e.into_inner())
}

fn hash<Q: Hash + ?Sized>(k: &Q) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    k.hash(&mut h);
    h.finish()
}

/// The stamp key of prefix `p` (`Stamps::read_prefix`): apart from any key's.
fn prefix_hash(p: &[u8]) -> u64 {
    hash(&("prefix", p))
}

/// The stamp key of dyadic interval `i` of width `2^level` of ordered run `g` (`Stamps::wrote_at`).
fn range_hash(g: u64, level: u32, i: u128) -> u64 {
    hash(&("range", g, level, i))
}

/// A key as its stamps name it (`Stamps::key`): for a writer that logs what it wrote and stamps
/// it again later (an undo).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StampKey(u64);

impl StampKey {
    /// The key's bytes: a prefix naming what it owns (a store table's rows, `wrote_bytes`).
    pub fn bytes(&self) -> [u8; 8] {
        self.0.to_be_bytes()
    }
}

/// A container's change stamps, owned by the container: its writes call `wrote`, its reads
/// `read`. Clones of a container share them (a persistent container's clone is the same
/// container at an earlier point: a mark, a view). Dropped with the container's last clone,
/// after which nothing that read it holds.
#[derive(Debug)]
pub struct Stamps(Arc<Mutex<Table>>, Arc<Owners>);

/// The clones of one container's stamps (`Stamps`), counted by the `Arc`.
#[derive(Debug, Default)]
struct Owners;

/// Stamps named by where they were made (`Effects`' causes), through a derived `Default` too.
impl Default for Stamps {
    #[track_caller]
    fn default() -> Stamps {
        Stamps(Arc::new(Mutex::new(Table::default())), Arc::default())
    }
}

impl Stamps {
    /// The stamps of a container named `name` (what `Effects` reports a key due by).
    pub fn named(name: &'static str) -> Stamps {
        Stamps(Arc::new(Mutex::new(Table { name: Some(name), ..Table::default() })), Arc::default())
    }

    /// The stamps of a container of type `C`, named by it.
    pub fn of<C: ?Sized>() -> Stamps {
        Stamps::named(std::any::type_name::<C>())
    }

    /// Names the container after its place (an index field): what `Effects` reports it by.
    pub fn rename(&self, name: &'static str) {
        lock(&self.0).name = Some(name);
    }

    /// The stamps of a container every write of which inside an `Undoable` stretch is undone if
    /// the stretch is (the engine's store's rows): such a stretch undone restores every stamp of
    /// the container it moved (`Undoable::end`), so nothing that read the container moves. The container's undo stamps again, inside `undoing`, every key
    /// the undone writes stamped: debug builds check it.
    pub fn undoable(self) -> Stamps {
        lock(&self.0).undoable = true;
        self
    }

    /// The stamps of a container a stretch's undo puts back by value (a persistent container
    /// restored from its clone at the stretch's start, `Core::rollback_to`): undoable, but the
    /// container writes nothing at its undo, so the debug check of `undoing` does not apply; the
    /// stretch's undo logs again, as written, each key the stretch moved, so its followers settle
    /// again, and a `Feed` is given each key written through `wrote_added` or `wrote_removed`
    /// that the undo may bring back (and one it takes away again: the reader finds it absent).
    pub fn restored(self) -> Stamps {
        {
            let mut t = lock(&self.0);
            t.undoable = true;
            t.restored = true;
        }
        self
    }

    /// The stamps of a container written only by the acts of the verdict table at place
    /// `stratum` of the fixed order (`Verdicts`): a table earlier in the order reading it is a
    /// debug failure, naming the container.
    pub fn stratum(self, stratum: u8) -> Stamps {
        lock(&self.0).stratum = Some(stratum);
        self
    }

    /// Key `h` written or removed (`Table::wrote`), noted for an undo first, and the removal
    /// stamps pruned when due.
    fn write(&self, t: &mut Table, h: u64, present: bool, added: Option<Arc<dyn std::any::Any + Send + Sync>>) {
        self.write_keyed(t, h, present, added, None);
    }

    /// `write`, `key` the key itself for a restored table's undo to log again (`restored`).
    fn write_keyed(&self, t: &mut Table, h: u64, present: bool, added: Option<Arc<dyn std::any::Any + Send + Sync>>, key: Option<Arc<dyn std::any::Any + Send + Sync>>) {
        if let Some(k) = key {
            relog_note(&self.0, t, h, k);
        }
        undo_note(&self.0, t, Some(h), &[], false);
        if t.wrote(h, present, added) && PRUNING.get() {
            let pruned: Vec<u64> = t.removed.iter().copied().collect();
            undo_note(&self.0, t, None, &pruned, true);
            t.prune();
        }
    }

    /// Key `k` was written (`present`) or removed.
    pub fn wrote<Q: Hash + ?Sized>(&self, k: &Q, present: bool) {
        self.write(&mut lock(&self.0), hash(k), present, None);
    }

    /// `k`'s stamp key.
    pub fn key<Q: Hash + ?Sized>(k: &Q) -> StampKey {
        StampKey(hash(k))
    }

    /// `wrote` of a key named by its stamp key.
    pub fn wrote_key(&self, k: StampKey, present: bool) {
        self.write(&mut lock(&self.0), k.0, present, None);
    }

    /// Byte key `k` was written or removed: moves what read it and what read a prefix of it
    /// (`read_prefix`).
    pub fn wrote_bytes(&self, k: &[u8], present: bool) {
        let mut t = lock(&self.0);
        self.write(&mut t, hash(k), present, None);
        let v = t.ver;
        let under: Vec<u64> = t.prefixes.iter().filter_map(|(n, ps)| k.get(..*n).map(prefix_hash).filter(|h| ps.contains(h))).collect();
        for h in under {
            undo_note(&self.0, &t, Some(h), &[], false);
            t.keys.insert(h, v);
            t.log(Logged::Key { h, present: true, added: None });
        }
    }

    /// `wrote(k, present)` by a container that knows whether `k` was absent before (`added`):
    /// a `Feed` on it is given `k`.
    pub fn wrote_added<Q: Hash + Clone + Send + Sync + 'static>(&self, k: &Q, present: bool, added: bool) {
        let mut t = lock(&self.0);
        let keep = t.restored && in_stretch();
        // the key itself goes to the log only while a reader may take it
        let logged = added && present && !t.marks.is_empty();
        let arc = (keep || logged).then(|| Arc::new(k.clone()) as Arc<dyn std::any::Any + Send + Sync>);
        let key = if logged { arc.clone() } else { None };
        self.write_keyed(&mut t, hash(k), present, key, arc.filter(|_| keep));
    }

    /// Key `k` removed, kept in the log for a `Removals` reader.
    pub fn wrote_removed<Q: Hash + Clone + Send + Sync + 'static>(&self, k: &Q) {
        let mut t = lock(&self.0);
        let keep = t.restored && in_stretch();
        let logged = !t.marks.is_empty();
        let arc = (keep || logged).then(|| Arc::new(k.clone()) as Arc<dyn std::any::Any + Send + Sync>);
        let key = if logged { arc.clone() } else { None };
        self.write_keyed(&mut t, hash(k), false, key, arc.filter(|_| keep));
    }

    /// A reader's cursor over the keys this container adds from now on (`wrote_added`).
    pub fn feed<K: Clone + 'static>(&self) -> Feed<K> {
        Feed::new(self.0.clone())
    }

    /// A reader's cursor over the keys this container removes from now on (`wrote_removed`).
    pub fn removals<K: Clone + 'static>(&self) -> Removals<K> {
        Removals(Feed::new(self.0.clone()))
    }

    /// The container changed, but no key's value: moves only what read it whole.
    pub fn moved(&self) {
        let mut t = lock(&self.0);
        undo_note(&self.0, &t, None, &[], false);
        t.tick();
        t.log(Logged::Whole);
    }

    /// The container changed in a way no key names.
    pub fn wrote_all(&self) {
        let mut t = lock(&self.0);
        let all: Vec<u64> = t.keys.keys().copied().collect();
        undo_note(&self.0, &t, None, &all, true);
        #[cfg(debug_assertions)]
        undo_all(&self.0);
        let v = t.tick();
        t.absent = [v; ABSENT_BUCKETS];
        t.keys.clear();
        t.removed.clear();
        t.log(Logged::All);
    }

    /// Key `k`'s stamp now, read by no memo: equal at two times, `k` was not written or removed
    /// between (a copy of what `k` held that checks itself, as `Transaction::local_stamp`'s callers).
    pub fn stamp<Q: Hash + ?Sized>(&self, k: &Q) -> u64 {
        lock(&self.0).stamp(Some(hash(k)))
    }

    /// Key `k` is read: the memo computing, if any, depends on it.
    pub fn read<Q: Hash + ?Sized>(&self, k: &Q) {
        record(&self.0, || Some(hash(k)));
    }

    /// `read` of a key named by its stamp key.
    pub fn read_key(&self, k: StampKey) {
        record(&self.0, || Some(k.0));
    }

    /// Every byte key starting with `p` is read (a scan): moved by a write of any such key
    /// (`wrote_bytes`) from now on, if a memo or settle computing on this thread keeps the read.
    /// A prefix first read takes the container's whole stamp: the writes under it before then
    /// stamped no prefix, so an older stamp could stand for a scan that changed since (a read at
    /// an older view would take it as its own).
    pub fn read_prefix(&self, p: &[u8]) {
        // only a read this thread's computation keeps: a memo computing on another thread must
        // not change this container's stamps
        if computing() {
            let h = prefix_hash(p);
            {
                let mut t = lock(&self.0);
                if t.prefixes.entry(p.len()).or_default().insert(h) {
                    let v = t.ver;
                    t.keys.insert(h, v);
                }
            }
            record(&self.0, || Some(h));
        }
    }

    /// Place `at` of ordered run `g` was written: moves what read a range of `g` holding it
    /// (`read_range`), nothing else. Stamps each dyadic interval holding `at` (one per power of
    /// two), so a range read is moved exactly by the writes inside it; one `empty` says holds no
    /// place now (its places `lo..=hi`) is stamped as a removal, so the stamps of a run whose
    /// places come and go stay proportional to the places it holds (`Table::prune`).
    pub fn wrote_at<G: Hash + ?Sized>(&self, g: &G, at: u64, empty: impl Fn(u64, u64) -> bool) {
        let g = hash(g);
        let mut t = lock(&self.0);
        for level in 0..=64u32 {
            let i = u128::from(at) >> level;
            let lo = u64::try_from(i << level).unwrap_or(u64::MAX);
            let hi = u64::try_from(((i + 1) << level) - 1).unwrap_or(u64::MAX);
            self.write(&mut t, range_hash(g, level, i), !empty(lo, hi), None);
        }
    }

    /// Places `lo..=hi` of ordered run `g` are read: moved by a write of a place inside them
    /// (`wrote_at`) alone, read as the fewest dyadic intervals covering them (at most two per
    /// power of two).
    pub fn read_range<G: Hash + ?Sized>(&self, g: &G, lo: u64, hi: u64) {
        if lo > hi || RECORDING.load(Ordering::Relaxed) == 0 {
            return;
        }
        let g = hash(g);
        let (mut at, end) = (u128::from(lo), u128::from(hi) + 1);
        while at < end {
            // the widest interval starting at `at` and ending inside the range
            let mut level = at.trailing_zeros().min(64);
            while at + (1u128 << level) > end {
                level -= 1;
            }
            let h = range_hash(g, level, at >> level);
            record(&self.0, || Some(h));
            at += 1u128 << level;
        }
    }

    /// The whole container is read.
    pub fn read_all(&self) {
        record(&self.0, || None);
    }

    /// How many keys are stamped present: the stamps' size, less removals due a prune.
    pub fn held(&self) -> usize {
        let t = lock(&self.0);
        t.keys.len() - t.removed.len()
    }

    /// The container's latest stamp, readable where the container is not (`Changes`).
    pub fn counter(&self) -> Changes {
        Changes(self.0.clone())
    }

    /// A handle reading this container's keys (`Reader`).
    pub fn reader(&self) -> Reader {
        Reader(self.0.clone())
    }
}

/// The memo computing, if any, depends on `key()` of table `t` (`None`: the whole container).
fn record(t: &Arc<Mutex<Table>>, key: impl FnOnce() -> Option<u64>) {
    if RECORDING.load(Ordering::Relaxed) == 0 {
        return;
    }
    let key = key();
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        let Some(top) = f.last_mut() else { return };
        top.note((Arc::as_ptr(t) as usize, key), || Dep::new(t, key));
    });
}

/// A key of a table, by the table's address and the key's hash (`None`: the whole).
#[cfg(debug_assertions)]
type TableKey = (usize, Option<u64>);

/// An undoable table's stamps before an `Undoable` stretch first moved them: what an undo of
/// the stretch restores (`Undoable::end`).
struct Saved {
    table: Arc<Mutex<Table>>,
    ver: u64,
    /// Per key moved, its own stamp (`None`: its bucket's) and whether it was a removal's.
    keys: HashMap<u64, (Option<u64>, bool), Ids>,
    absent: Option<[u64; ABSENT_BUCKETS]>,
    /// A restored table's keys the stretch wrote with themselves, logged again by its undo
    /// (`Stamps::restored`).
    relog: HashMap<u64, Arc<dyn std::any::Any + Send + Sync>, Ids>,
}

impl Saved {
    /// Restores the table's stamps to these, a restored table's keys logged again first.
    fn restore(&self) {
        let mut t = lock(&self.table);
        // a restored table wrote nothing at its undo: its followers are told every key the
        // stretch moved, as an undo writing them would
        if t.restored && !t.marks.is_empty() {
            for h in self.keys.keys() {
                t.tick();
                t.log(Logged::Key { h: *h, present: true, added: self.relog.get(h).cloned() });
            }
            if self.absent.is_some() {
                t.tick();
                t.log(Logged::All);
            }
        }
        t.ver = self.ver;
        for (h, (own, removed)) in &self.keys {
            match own {
                Some(v) => t.keys.insert(*h, *v),
                None => t.keys.remove(h),
            };
            if *removed {
                t.removed.insert(*h);
            } else {
                t.removed.remove(h);
            }
        }
        if let Some(a) = self.absent {
            t.absent = a;
        }
    }

    /// `later`, saved by a stretch inside this one and kept: what it saved that this did not.
    fn merge(&mut self, later: Saved) {
        for (h, k) in later.keys {
            self.keys.entry(h).or_insert(k);
        }
        self.absent = self.absent.or(later.absent);
        for (h, k) in later.relog {
            self.relog.entry(h).or_insert(k);
        }
    }
}

/// An `Undoable` stretch open.
struct Stretch {
    /// Per undoable table it moved (by address), its stamps before.
    saved: HashMap<usize, Saved, Ids>,
    /// Debug builds: per (undoable table, key or `None` for the whole) it wrote, the table and
    /// whether its last write was the container undoing its own (`undoing`). Ended undone, each
    /// must be: else a container marked undoable kept a write the stretch's undo should have
    /// undone (`Undoable::end`).
    #[cfg(debug_assertions)]
    undone: HashMap<TableKey, (Arc<Mutex<Table>>, bool), Ids>,
}

thread_local! {
    /// The `Undoable` stretches open on this thread, innermost last.
    static UNDOABLE: RefCell<Vec<Stretch>> = const { RefCell::new(Vec::new()) };
}

#[cfg(debug_assertions)]
thread_local! {
    /// Containers undoing their own writes on this thread (`undoing`).
    static UNDOING: Cell<usize> = const { Cell::new(0) };
    /// The entries the undo check kept on this thread (`undoable_writes_noted`).
    static NOTED: Cell<u64> = const { Cell::new(0) };
}

/// Debug builds: the keys of undoable containers written in each `Undoable` stretch ended on
/// this thread so far, each counted once per stretch (the undo check's work; 0 in release builds).
pub fn undoable_writes_noted() -> u64 {
    #[cfg(debug_assertions)]
    return NOTED.get();
    #[cfg(not(debug_assertions))]
    0
}

/// Runs `f`, a container undoing its own writes (a store transaction's rows undone): debug
/// builds check that a stretch ended undone leaves no write of an undoable container
/// (`Stamps::undoable`) but those such an undo wrote again after it (`Undoable::end`), so a container marked undoable that a rollback leaves as written is loud.
pub fn undoing<R>(f: impl FnOnce() -> R) -> R {
    #[cfg(debug_assertions)]
    struct Undoing;
    #[cfg(debug_assertions)]
    impl Drop for Undoing {
        fn drop(&mut self) {
            UNDOING.set(UNDOING.get() - 1);
        }
    }
    #[cfg(debug_assertions)]
    let _u = {
        UNDOING.set(UNDOING.get() + 1);
        Undoing
    };
    f()
}

/// Whether an `Undoable` stretch is open on this thread.
fn in_stretch() -> bool {
    UNDOABLE.with(|u| !u.borrow().is_empty())
}

impl Saved {
    fn of(t: &Arc<Mutex<Table>>, table: &Table) -> Saved {
        Saved { table: t.clone(), ver: table.ver, keys: HashMap::default(), absent: None, relog: HashMap::default() }
    }
}

/// Restored table `t` (`table`, locked) writes key `h` with itself (`key`): the innermost
/// stretch's undo logs it again (`Stamps::restored`).
fn relog_note(t: &Arc<Mutex<Table>>, table: &Table, h: u64, key: Arc<dyn std::any::Any + Send + Sync>) {
    UNDOABLE.with(|u| {
        let mut u = u.borrow_mut();
        let Some(top) = u.last_mut() else { return };
        let s = top.saved.entry(Arc::as_ptr(t) as usize).or_insert_with(|| Saved::of(t, table));
        s.relog.entry(h).or_insert(key);
    });
}

/// Table `t` (`table`, locked) of an undoable container is about to move its whole stamp, the
/// stamp of key `written` (a write the container's undo must write again) and of keys `also`
/// (a prune's, a `wrote_all`'s), and its buckets' stamps if `absent`: the innermost `Undoable`
/// stretch keeps them as they were before its first move of each.
fn undo_note(t: &Arc<Mutex<Table>>, table: &Table, written: Option<u64>, also: &[u64], absent: bool) {
    if !table.undoable {
        return;
    }
    UNDOABLE.with(|u| {
        let mut u = u.borrow_mut();
        let Some(top) = u.last_mut() else { return };
        let p = Arc::as_ptr(t) as usize;
        let s = top.saved.entry(p).or_insert_with(|| Saved::of(t, table));
        for h in written.iter().chain(also) {
            s.keys.entry(*h).or_insert_with(|| (table.keys.get(h).copied(), table.removed.contains(h)));
        }
        if absent && s.absent.is_none() {
            s.absent = Some(table.absent);
        }
        #[cfg(debug_assertions)]
        {
            let undoing = UNDOING.get() > 0;
            for k in std::iter::once(None).chain(written.map(Some)) {
                match top.undone.entry((p, k)) {
                    std::collections::hash_map::Entry::Occupied(mut e) => e.get_mut().1 = undoing,
                    // an undo of a write from before the stretch is no part of it
                    std::collections::hash_map::Entry::Vacant(e) if !undoing => {
                        e.insert((t.clone(), false));
                    }
                    std::collections::hash_map::Entry::Vacant(_) => {}
                }
            }
        }
    });
}

/// Debug builds: table `t` moved every key (`wrote_all`); inside an undo (`undoing`), that wrote
/// again every key of it the innermost stretch wrote.
#[cfg(debug_assertions)]
fn undo_all(t: &Arc<Mutex<Table>>) {
    if UNDOING.get() == 0 {
        return;
    }
    let p = Arc::as_ptr(t) as usize;
    UNDOABLE.with(|u| {
        if let Some(top) = u.borrow_mut().last_mut() {
            for ((q, _), (_, d)) in top.undone.iter_mut() {
                if *q == p {
                    *d = true;
                }
            }
        }
    });
}

/// A stretch of writes that may be undone whole (a transaction): ended undone, every undoable
/// container (`Stamps::undoable`) holds again what it held at the start, and has again every
/// stamp it had then, so nothing that read it moves: neither a memo kept from before nor one
/// whose computation ran the stretch (a trial), which depends on what it read, not on its own
/// undone writes. A frame open across the stretch that read such a container inside it read
/// what the stretch made of the frame's earlier reads, which still give it: those reads are
/// moved to the stamps restored. Stamps are never given twice (`Table::seq`), so what read a
/// stamp made inside the stretch moves. Debug builds check the claim each undoable container
/// makes: ended undone, its every write in the stretch was undone by it (`undoing`).
pub struct Undoable {
    depth: usize,
    /// Each frame open at the start, the reads it had noted by then.
    frames: Vec<usize>,
    ended: bool,
}

impl Undoable {
    pub fn start() -> Undoable {
        let frames: Vec<usize> = if RECORDING.load(Ordering::Relaxed) != 0 { FRAMES.with(|fr| fr.borrow().iter().map(|f| f.deps.len()).collect()) } else { Vec::new() };
        let depth = UNDOABLE.with(|u| {
            let mut u = u.borrow_mut();
            u.push(Stretch {
                saved: HashMap::default(),
                #[cfg(debug_assertions)]
                undone: HashMap::default(),
            });
            u.len() - 1
        });
        Undoable { depth, frames, ended: false }
    }

    /// The stretch ends, `undone` or kept: what it wrote counts toward the stretch around it.
    pub fn end(self, undone: bool) {
        self.finish(|_| undone);
    }

    /// The stretch ends with only the containers put back by value undone (`Stamps::restored`):
    /// a transaction whose store work may have landed in part, whose in-memory state went back
    /// whole. The rest is kept.
    pub fn end_values(self) {
        self.finish(|t| t.restored);
    }

    /// Ends the stretch, undoing the tables `undo` names and keeping the rest.
    fn finish(mut self, undo: impl Fn(&Table) -> bool) {
        self.ended = true;
        let Some(mut stretch) = UNDOABLE.with(|u| u.borrow_mut().drain(self.depth..).next()) else {
            return;
        };
        #[cfg(debug_assertions)]
        NOTED.set(NOTED.get() + stretch.undone.len() as u64);
        #[cfg(debug_assertions)]
        {
            let mut left: Vec<String> = stretch.undone.iter().filter(|(_, (t, d))| !d && { let t = lock(t); undo(&t) && !t.restored }).map(|((_, k), (t, _))| {
                let t = lock(t);
                let name = t.name.map(str::to_string).unwrap_or_else(|| format!("{}:{}", t.born.file(), t.born.line()));
                format!("{name} {}", k.map_or("whole".to_string(), |h| format!("{h:x}")))
            }).collect();
            left.sort();
            assert!(left.is_empty(), "an undone `Undoable` stretch left writes of containers marked undoable (`Stamps::undoable`) that no undo of theirs (`memo::undoing`) wrote again: {left:?}");
        }
        let (undone, kept): (HashMap<usize, Saved, Ids>, HashMap<usize, Saved, Ids>) = std::mem::take(&mut stretch.saved).into_iter().partition(|(_, s)| undo(&lock(&s.table)));
        // kept: its writes are the outer stretch's
        UNDOABLE.with(|u| {
            let mut u = u.borrow_mut();
            let Some(outer) = u.last_mut() else { return };
            for (p, s) in kept {
                match outer.saved.entry(p) {
                    std::collections::hash_map::Entry::Occupied(mut e) => e.get_mut().merge(s),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(s);
                    }
                }
            }
            #[cfg(debug_assertions)]
            for (k, (t, d)) in std::mem::take(&mut stretch.undone) {
                if !undo(&lock(&t)) {
                    outer.undone.entry(k).or_insert_with(|| (t, false)).1 = d;
                }
            }
        });
        for s in undone.values() {
            s.restore();
        }
        if self.frames.is_empty() || undone.is_empty() {
            return;
        }
        FRAMES.with(|fr| {
            for (frame, at) in fr.borrow_mut().iter_mut().zip(&self.frames) {
                for d in frame.deps.iter_mut().skip(*at) {
                    if undone.contains_key(&d.id().0) {
                        d.seen = lock(&d.table).stamp(d.key());
                    }
                }
            }
        });
    }
}

impl Drop for Undoable {
    fn drop(&mut self) {
        if !self.ended {
            UNDOABLE.with(|u| u.borrow_mut().truncate(self.depth));
        }
    }
}

/// A container's key reads (`Stamps::read`), made away from the container (`Stamps::reader`): for
/// a view of it handed out, read key by key as it is used.
#[derive(Debug)]
pub struct Reader(Arc<Mutex<Table>>);

impl Reader {
    pub fn read<Q: Hash + ?Sized>(&self, k: &Q) {
        record(&self.0, || Some(hash(k)));
    }
}

/// A container's latest stamp read away from the container (`Stamps::counter`): equal at two
/// times, it did not change between.
#[derive(Debug)]
pub struct Changes(Arc<Mutex<Table>>);

impl Changes {
    pub fn get(&self) -> u64 {
        lock(&self.0).seq
    }
}

impl Default for Changes {
    fn default() -> Changes {
        Changes(Arc::new(Mutex::new(Table::default())))
    }
}

/// A copy's count is its copied container's (`copied`).
impl Clone for Changes {
    fn clone(&self) -> Changes {
        Changes(copied(&self.0))
    }
}

/// A table of the world being copied (`crate::copying`): the copy's one table for it, its
/// stamps and log as they are, no reader's marks; outside a copy, a table of its own.
fn copied(t: &Arc<Mutex<Table>>) -> Arc<Mutex<Table>> {
    crate::copying::remap(t, |m| {
        // each reader copied with the world marks the copy again (`effects::cloned_table`)
        let mut t = lock(m).clone();
        t.marks.clear();
        // a copied cutoff links its own (`Cutoff::clone`)
        t.lazy = None;
        Mutex::new(t)
    })
}

/// The same stamps: a clone of a container is that container at another point. Inside a world
/// copy (`crate::copying`), the same stamps on a table of the copy's own (`copied`), so the
/// copied memos that read the original's hold in the copy exactly while they would in the
/// original.
impl Clone for Stamps {
    fn clone(&self) -> Stamps {
        if crate::copying::in_copy() {
            return Stamps(copied(&self.0), crate::copying::remap(&self.1, |_| Owners));
        }
        Stamps(self.0.clone(), self.1.clone())
    }
}

impl Drop for Stamps {
    fn drop(&mut self) {
        // another clone of the container lives on; a table no reader holds (no memo read it, no
        // `Effects` or `Feed` follows it) moves nothing
        let owners = Arc::strong_count(&self.1);
        if owners > 1 || Arc::strong_count(&self.0) == owners {
            return;
        }
        let mut t = lock(&self.0);
        t.seq = u64::MAX;
        t.ver = u64::MAX;
        t.absent = [u64::MAX; ABSENT_BUCKETS];
        t.keys.clear();
        t.removed.clear();
        t.log(Logged::All);
    }
}

/// What a read at a committed view checks derived values by (notes/committed-views.md,
/// Derived values at a view): the view's horizon `h`, the process's stamp when it was published
/// (`STAMPS`), and every cutoff's keys due then (`Due`). A derived value is valid at a read when
/// every read it made holds now, every stamp it saw is at most `h`, every cutoff row it read was
/// not due at `h`, and the read's time is inside its interval: nothing it read changed since the
/// view, and the view's state is what it read. A view never changes, so what a read there
/// computes over a stamp newer than `h` is valid at that view alone: it is kept in the memo's
/// slot for the view, never in the table the writer and later views share.
pub struct Horizon {
    h: u64,
    /// Views published so far: a memo's slot holds the newest view's answers.
    id: u64,
    due: Due,
}

/// The cutoffs' keys due at a view's publish (`Cutoff::freeze`), by the cutoff's rows.
#[derive(Default)]
pub struct Due(HashMap<usize, (Arc<Mutex<Table>>, RowHashes), Ids>);

/// The hashes of some rows of a cutoff (`Due`).
type RowHashes = Arc<std::collections::HashSet<u64, Ids>>;

impl Due {
    /// Whether the row of hash `key` of the rows `t` was due (`None`: any of them).
    fn has(&self, t: &Arc<Mutex<Table>>, key: Option<u64>) -> bool {
        self.0.get(&(Arc::as_ptr(t) as usize)).is_some_and(|(_, s)| key.map_or(!s.is_empty(), |h| s.contains(&h)))
    }
}

static VIEWS: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The view this thread reads at (`Horizon::read`); none: the writer's rule.
    static READING: RefCell<Option<Arc<Horizon>>> = const { RefCell::new(None) };
}

impl Horizon {
    /// A view at the stamps of now, its cutoffs' due keys `due`: for the writer, between two
    /// transactions.
    pub fn publish(due: Due) -> Arc<Horizon> {
        Arc::new(Horizon { h: STAMPS.load(Ordering::Acquire), id: VIEWS.fetch_add(1, Ordering::AcqRel) + 1, due })
    }

    /// `f` read at this view on this thread: memos and cutoffs take only what is valid here and
    /// keep by the view rule, and a cutoff refreshes nothing.
    pub fn read<T>(self: &Arc<Self>, f: impl FnOnce() -> T) -> T {
        struct Restore(Option<Arc<Horizon>>);
        impl Drop for Restore {
            fn drop(&mut self) {
                READING.with(|r| *r.borrow_mut() = self.0.take());
            }
        }
        let _r = Restore(READING.with(|r| r.borrow_mut().replace(self.clone())));
        f()
    }
}

/// Whether this thread may use or keep a value checked by a live stamp `s` (a cache keyed by
/// `Stamps::stamp`): the writer always; a read at a view only at `s` at most the view's horizon,
/// as the view's state is what wrote it then.
pub fn stamp_holds_here(s: u64) -> bool {
    READING.with(|r| r.borrow().as_ref().is_none_or(|v| s <= v.h))
}

/// The view this thread reads at, if any (`Horizon::read`).
fn reading() -> Option<Arc<Horizon>> {
    READING.with(|r| r.borrow().clone())
}

/// One thing a memo read, and the stamp it had. Every memo, `Effects` key and `Cutoff` row keeps
/// one per read, so it is packed: 32 bytes (`a_dep_is_32_bytes`).
#[derive(Clone, Debug)]
struct Dep {
    table: Arc<Mutex<Table>>,
    /// The key's hash, unless `whole`.
    key: u64,
    seen: u64,
    /// A read of the whole container, not of `key`.
    whole: bool,
}

impl Dep {
    /// A read of `key` of table `t` (`None`: the whole) at its stamp now.
    fn new(t: &Arc<Mutex<Table>>, key: Option<u64>) -> Dep {
        Dep { table: t.clone(), key: key.unwrap_or(0), seen: lock(t).stamp(key), whole: key.is_none() }
    }
    /// The key read (`None`: the whole container).
    fn key(&self) -> Option<u64> {
        (!self.whole).then_some(self.key)
    }
    /// Whether the read still has the stamp it saw, and, on a cutoff's rows, its row is not due
    /// there and holds at this thread's judging time (`Lazy`). The writer's rule.
    fn holds(&self) -> bool {
        let (stamp, lazy) = {
            let t = lock(&self.table);
            (t.stamp(self.key()), t.lazy.clone())
        };
        stamp == self.seen && lazy.and_then(|l| l.upgrade()).is_none_or(|l| !l.stale(self.key()) && l.row_holds(self.key()))
    }
    /// The container and key read, whatever the stamp.
    fn id(&self) -> (usize, Option<u64>) {
        (Arc::as_ptr(&self.table) as usize, self.key())
    }
}

/// What the memo computing on this thread has read so far.
#[derive(Default)]
pub(crate) struct Frame {
    /// A memo or `Effects` computing (`recorded_frame`), not an `Unrecorded` hold.
    computing: bool,
    deps: Vec<Dep>,
    /// Each dep's place in `deps`, by `Dep::id`.
    seen: HashMap<(usize, Option<u64>), usize, Ids>,
    /// `Clock` bounds held over this frame (`Clock::bound`, `Clock::at`): while one is, the
    /// time it reads is that bound's (`Clock::now`).
    bounded: u32,
    /// The times its answer holds over, one span per clock read (`Clock`).
    spans: Vec<Span>,
}

impl Frame {
    /// The answer holds only over `s` too: intersected with what it holds over on that clock.
    fn narrow(&mut self, s: Span) {
        match self.spans.iter_mut().find(|x| x.same_clock(&s)) {
            Some(x) => {
                x.from = x.from.max(s.from);
                x.to = x.to.min(s.to).max(x.from);
                x.whole |= s.whole;
            }
            None => self.spans.push(s),
        }
    }

    /// A read of `id`; `dep` makes its dep when it is the first.
    fn note(&mut self, id: (usize, Option<u64>), dep: impl FnOnce() -> Dep) {
        if let std::collections::hash_map::Entry::Vacant(v) = self.seen.entry(id) {
            v.insert(self.deps.len());
            self.deps.push(dep());
        }
    }
}

/// Every change of any container's stamps in the process (`writes`).
static WRITES: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The changes of `WRITES` made on this thread, outside debug checks (`costs::pausing`).
    static WRITES_HERE: Cell<u64> = const { Cell::new(0) };
}

/// Counts the changes of every container's stamps in the process (a write, a move, a drop a
/// reader holds): equal at two times, no stamped container changed between, so a follower at its
/// fixed point at the first has nothing to do at the second (`Quiet`). Writes on other threads
/// count too: they cost a follow, never a missed change.
pub fn writes() -> u64 {
    WRITES.load(Ordering::Relaxed)
}

/// Whether a skip on `writes` (`Quiet::holds`, `Cutoff`'s due keys) may be taken now. Debug
/// builds: false at random while skips miss (`OSIS_QUIET_MISS=1`, or `missing_skips` on this
/// thread), so a test shows any state that depends on whether a skip was taken, which other
/// threads' writes decide (notes/test-harnesses.md, Skips that miss).
pub fn skip_allowed() -> bool {
    #[cfg(debug_assertions)]
    {
        static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if MISSING.get() || *ENV.get_or_init(|| crate::testenv::u64_var("OSIS_QUIET_MISS") == Some(1)) {
            return MISS_RNG.with(|r| {
                // xorshift64, seeded per thread from the process's random hasher
                let mut x = r.get();
                if x == 0 {
                    x = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), 0u8) | 1;
                }
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                r.set(x);
                x & 1 == 0
            });
        }
    }
    true
}

#[cfg(debug_assertions)]
thread_local! {
    /// `missing_skips` holds on this thread.
    static MISSING: Cell<bool> = const { Cell::new(false) };
    static MISS_RNG: Cell<u64> = const { Cell::new(0) };
}

/// While held, skips on `writes` miss at random on this thread (`skip_allowed`; debug builds).
pub struct MissingSkips(#[cfg(debug_assertions)] bool);

/// Makes skips on `writes` miss at random on this thread until the guard drops (debug builds).
pub fn missing_skips() -> MissingSkips {
    MissingSkips(
        #[cfg(debug_assertions)]
        MISSING.replace(true),
    )
}

#[cfg(debug_assertions)]
impl Drop for MissingSkips {
    fn drop(&mut self) {
        MISSING.set(self.0);
    }
}

/// A follower's fixed point (`Engine::follow`'s parts, `Cutoff`): `writes` when one of its
/// follows ended having written nothing. While that stands and the follower has nothing pending
/// (`Effects::idle`), a follow would find nothing due and write nothing: it may return at once.
/// Another thread's writes (another engine's) break it, so whether a follow runs depends on the
/// process; whether this thread's own writes owed it (`holds_here`) is a function of the
/// follower's history, as a count of follows must be.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quiet {
    all: Option<u64>,
    here: Option<u64>,
}

/// Where a follow began (`Quiet::begin`): `writes`, and this thread's share of them.
#[derive(Clone, Copy, Debug)]
pub struct Begun {
    all: u64,
    here: u64,
}

impl Quiet {
    /// Whether a follow of an `idle` follower has nothing to do.
    pub fn holds(&self, idle: bool) -> bool {
        idle && self.all == Some(writes()) && skip_allowed()
    }

    /// `holds` counting this thread's writes alone: what decides whether a follow is counted. A
    /// follow it skips is one only another thread's writes ran (it finds nothing due).
    pub fn holds_here(&self, idle: bool) -> bool {
        idle && self.here == Some(WRITES_HERE.get())
    }

    /// A follow begins: the mark `ended` compares with.
    pub fn begin() -> Begun {
        Begun { all: writes(), here: WRITES_HERE.get() }
    }

    /// The follow begun at `from` ended, `ok` if it succeeded: a fixed point when nothing was
    /// written since `from`.
    pub fn ended(&mut self, from: Begun, ok: bool) {
        self.all = (ok && writes() == from.all).then_some(from.all);
        self.here = (ok && WRITES_HERE.get() == from.here).then_some(from.here);
    }
}

/// Memos computing, on any thread: reads look at their thread's frames only while it is not 0.
static RECORDING: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static FRAMES: RefCell<Vec<Frame>> = const { RefCell::new(Vec::new()) };
    /// Debug comparisons running on this thread (`Memo::compare`).
    static COMPARING: Cell<u32> = const { Cell::new(0) };
}

thread_local! {
    /// Whether removal stamps written on this thread are pruned when due (`prune_removals`).
    static PRUNING: Cell<bool> = const { Cell::new(true) };
}

/// Tests: from now on, removal stamps written on this thread are pruned when due
/// (`Table::prune`) only if `on`, as by default. A test counting work per round turns it off: a
/// prune is amortized over the removals since the last, so the round it lands in pays readers
/// that no change of that round moved.
pub fn prune_removals(on: bool) {
    PRUNING.set(on);
}

#[cfg(debug_assertions)]
thread_local! {
    /// Whether `Effects` on this thread compare (`check_effects`).
    static EFFECT_CHECKS: Cell<bool> = const { Cell::new(false) };
}

/// Debug builds: from now on, `Effects` on this thread give keys whose settle compares the
/// value with the one kept, though nothing it read moved, to find a read made without its stamp
/// (`effects::Checks`). Off by default: a comparison's settle warms caches and runs owners'
/// functions, so tests that count work leave it off; random-history worlds turn it on.
pub fn check_effects(on: bool) {
    #[cfg(debug_assertions)]
    EFFECT_CHECKS.set(on);
    #[cfg(not(debug_assertions))]
    let _ = on;
}

/// Whether `Effects` on this thread compare (`check_effects`).
#[cfg(debug_assertions)]
pub(crate) fn effect_checks() -> bool {
    EFFECT_CHECKS.get()
}

/// Runs `f` as a debug comparison (`comparing`).
fn comparing_run<T>(f: impl FnOnce() -> T) -> T {
    struct Comparing;
    impl Drop for Comparing {
        fn drop(&mut self) {
            COMPARING.set(COMPARING.get() - 1);
        }
    }
    COMPARING.set(COMPARING.get() + 1);
    let _comparing = Comparing;
    f()
}

/// Whether a memo's debug comparison is running on this thread: what it reads is the
/// comparison's, so a memo hit inside it counts toward no comparison of its own (`Checks`).
pub fn comparing() -> bool {
    COMPARING.get() > 0
}

/// A frame of reads opened on this thread (`recorded`, `unrecorded`): reads while it is open
/// land in it. Dropped, it cuts the stack back to the frames below it, so an unwind through it
/// leaves no frame for a later read to land in.
struct Open(usize);

impl Open {
    fn start(computing: bool) -> Open {
        RECORDING.fetch_add(1, Ordering::Relaxed);
        Open(FRAMES.with(|fr| {
            let mut fr = fr.borrow_mut();
            fr.push(Frame { computing, ..Frame::default() });
            fr.len() - 1
        }))
    }
}

/// Whether a memo or `Effects` settle is computing on this thread, its reads recorded (not
/// inside `unrecorded`): a read outside every stamped container here is a read it misses.
pub fn computing() -> bool {
    RECORDING.load(Ordering::Relaxed) != 0 && FRAMES.with(|fr| fr.borrow().last().is_some_and(|f| f.computing))
}

impl Drop for Open {
    fn drop(&mut self) {
        RECORDING.fetch_sub(1, Ordering::Relaxed);
        FRAMES.with(|fr| fr.borrow_mut().truncate(self.0));
    }
}

/// While held, what this thread reads goes to no memo computing (`unrecorded`). With no memo
/// computing on this thread it opens nothing, so its reads cost what any read outside a memo does.
pub struct Unrecorded {
    _open: Option<Open>,
}

impl Unrecorded {
    pub fn start() -> Unrecorded {
        Unrecorded { _open: FRAMES.with(|fr| !fr.borrow().is_empty()).then(|| Open::start(false)) }
    }
}

/// Runs `f` and returns what it read and the times its answer holds over.
fn recorded<T>(f: impl FnOnce() -> T) -> (T, Arc<[Dep]>, Box<[Span]>) {
    let (out, frame) = recorded_frame(f);
    (out, frame.deps.into(), frame.spans.into())
}

/// Runs `f` and returns its frame.
pub(crate) fn recorded_frame<T>(f: impl FnOnce() -> T) -> (T, Frame) {
    let _open = Open::start(true);
    let out = f();
    let frame = FRAMES.with(|fr| fr.borrow_mut().pop()).unwrap_or_default();
    (out, frame)
}

/// Runs `f` without the memo computing, if any, depending on what it reads: for a debug check
/// beside a read, so the check's own reads do not cover a read the code missed, and for the
/// work a transaction does around its function (`Engine::run`), which a memo's answer is not.
pub fn unrecorded<T>(f: impl FnOnce() -> T) -> T {
    let _open = Unrecorded::start();
    f()
}

/// The memo computing on this thread, if any, depends on `deps` too and holds only over `spans`
/// (it read a memo's answer).
fn depend(deps: &[Dep], spans: &[Span]) {
    depend_spans(spans);
    if RECORDING.load(Ordering::Relaxed) == 0 {
        return;
    }
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        let Some(top) = f.last_mut() else { return };
        for d in deps {
            top.note(d.id(), || d.clone());
        }
    });
}

#[derive(Clone)]
struct Entry<V> {
    value: V,
    /// What the answer read, those of one container side by side (`Entry::new`).
    deps: Arc<[Dep]>,
    groups: Box<[Group]>,
    /// The times it holds over: a hit needs this thread's judging time inside.
    spans: Box<[Span]>,
    /// The newest stamp it saw: a read at a view older than it does not take it (`Horizon`).
    newest: u64,
    /// Names this entry among every memo's (`Memo::held`, `Memo::amend`).
    generation: u64,
    #[cfg(debug_assertions)]
    checks: Checks,
}

/// Entries made so far, in every memo: each entry's `generation`.
static GENERATIONS: AtomicU64 = AtomicU64::new(0);

/// The reads `deps[start..end]` of an answer, all of one container, and that container's whole
/// stamp when they last all held (`None`: not looked at yet). While it stands every stamp of the
/// container does (`Table::ver`), so they hold without a key looked up: a hit costs a lock per
/// container read, not a lookup per key, until the container changes.
struct Group {
    start: usize,
    end: usize,
    /// The whole stamp plus one (0: not looked at; a dropped container's wraps to 0, never
    /// taken as held).
    held_at: AtomicU64,
}

impl Clone for Group {
    fn clone(&self) -> Group {
        Group { start: self.start, end: self.end, held_at: AtomicU64::new(self.held_at.load(Ordering::Relaxed)) }
    }
}

impl<V> Entry<V> {
    fn new(value: V, deps: Arc<[Dep]>, spans: Box<[Span]>, #[cfg(debug_assertions)] was: Option<Checks>) -> Entry<V> {
        let mut deps = deps.to_vec();
        deps.sort_by_key(|d| Arc::as_ptr(&d.table) as usize);
        let deps: Arc<[Dep]> = deps.into();
        let groups = groups(&deps);
        Entry {
            value,
            #[cfg(debug_assertions)]
            checks: Checks::new(&deps, &groups, was),
            groups,
            newest: deps.iter().map(|d| d.seen).max().unwrap_or(0),
            generation: GENERATIONS.fetch_add(1, Ordering::Relaxed) + 1,
            deps,
            spans,
        }
    }

    /// Whether it answers a read at `view` (none: the writer): every read holds now (a cutoff's
    /// row not due, for the writer now, at a view at its publish, and holding at the judging
    /// time), at a view every stamp it saw is at most the view's, and this thread judges
    /// inside its spans.
    fn hits(&self, view: Option<&Horizon>) -> bool {
        if view.is_some_and(|v| self.newest > v.h) || !spans_hold(&self.spans) {
            return false;
        }
        self.groups.iter().all(|g| {
            let deps = self.deps.get(g.start..g.end).unwrap_or_default();
            let Some(first) = deps.first() else { return true };
            let Some(lazy) = Self::group_stamps_hold(g, deps) else { return false };
            lazy.is_none_or(|l| {
                deps.iter().all(|d| {
                    let due = match view {
                        Some(v) => v.due.has(&first.table, d.key()),
                        None => l.stale(d.key()),
                    };
                    !due && l.row_holds(d.key())
                })
            })
        })
    }

    /// Whether every read still has the stamp it saw, whatever cutoff rows are due.
    fn stamps_hold(&self) -> bool {
        self.groups.iter().all(|g| Self::group_stamps_hold(g, self.deps.get(g.start..g.end).unwrap_or_default()).is_some())
    }

    /// Whether the reads `deps` of group `g` have their stamps: then the cutoff whose rows
    /// they are, if any.
    fn group_stamps_hold(g: &Group, deps: &[Dep]) -> Option<Option<Arc<dyn Lazy>>> {
        let Some(first) = deps.first() else { return Some(None) };
        let t = lock(&first.table);
        let ver = t.ver.wrapping_add(1);
        if ver == 0 || g.held_at.load(Ordering::Relaxed) != ver {
            if !deps.iter().all(|d| t.stamp(d.key()) == d.seen) {
                return None;
            }
            g.held_at.store(ver, Ordering::Relaxed);
        }
        Some(t.lazy.as_ref().and_then(Weak::upgrade))
    }
}

/// The runs of `deps` reading one container (`Group`).
fn groups(deps: &[Dep]) -> Box<[Group]> {
    let mut out: Vec<Group> = Vec::new();
    for (i, d) in deps.iter().enumerate() {
        match out.last_mut() {
            Some(g) if deps.get(g.start).is_some_and(|x| Arc::ptr_eq(&x.table, &d.table)) => g.end = i + 1,
            _ => out.push(Group { start: i, end: i + 1, held_at: AtomicU64::new(0) }),
        }
    }
    out.into()
}

/// Debug builds: when a kept answer is compared with a fresh run (`Memo::compare`), to find a
/// read the function made without its stamp. Such a read shows only once what it read changed
/// since the answer was last known right (kept or compared). Two schedules, each by powers and
/// each counted over a key's answers (an answer computed again carries its key's counts), so a
/// key's comparisons, each a run, grow with the log of its hits, not with its runs: the 1st,
/// 4th, 16th, ... hit at which a container its answer read has changed since that answer's last
/// such hit (`moves`), which finds a missed read whose container, or another container it
/// reads, changes with it; and its hits 16, 256, 4096, ... whatever changed, which finds one
/// that changes alone (a container it reads nothing of, a field in none) once the key is asked
/// often. A hit inside a comparison (`comparing`) counts for neither: the outer hit is compared.
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug)]
struct Checks {
    /// `moves` of this answer's reads at its last hit after a change.
    at: u128,
    /// The key's hits after a change.
    moved: u64,
    /// The key's hits.
    hits: u64,
}

#[cfg(debug_assertions)]
impl Checks {
    /// An answer's, carrying the key's counts from the answer it replaces (`was`).
    fn new(deps: &[Dep], groups: &[Group], was: Option<Checks>) -> Checks {
        let (moved, hits) = was.map_or((0, 0), |c| (c.moved, c.hits));
        Checks { at: moves(deps, groups), moved, hits }
    }

    /// A hit on an answer that read `deps`: whether
    /// to compare it.
    fn hit(&mut self, deps: &[Dep], groups: &[Group]) -> bool {
        if comparing() {
            return false;
        }
        self.hits += 1;
        let often = self.hits > 1 && at_power(self.hits, 4);
        let at = moves(deps, groups);
        if at == self.at {
            return often;
        }
        self.at = at;
        self.moved += 1;
        often || at_power(self.moved, 2)
    }
}

/// Whether the `n`th event of a schedule by powers of `2^step` is one to compare at.
#[cfg(debug_assertions)]
fn at_power(n: u64, step: u32) -> bool {
    n.is_power_of_two() && n.trailing_zeros().is_multiple_of(step)
}

/// The changes so far of the containers an entry read (`deps` in its `groups`), summed: it moves
/// exactly when one of them changed (each count only grows; a dropped container's goes to
/// `u64::MAX`).
#[cfg(debug_assertions)]
fn moves(deps: &[Dep], groups: &[Group]) -> u128 {
    groups.iter().filter_map(|g| deps.get(g.start)).map(|d| u128::from(lock(&d.table).ver)).sum()
}

/// A function of `K` and of what it reads through stamped containers, computed again only when
/// something it read changed. A memo read inside another's computation passes on what it read.
/// Shared by the writer and reads at views (`Horizon`): its tables lock per access, never across
/// a computation, so two threads may compute one key.
///
/// An answer no longer asked for stays until the memo has doubled since entries were last
/// checked (`SWEEP`), so a memo holds at most twice what is current plus what was asked since.
///
/// Its tables are shared by every handle `share` gives: a committed view's copy of the state
/// holds the writer's memos.
pub struct Memo<K, V>(Arc<MemoTables<K, V>>);

/// A memo's tables (`Memo`).
pub struct MemoTables<K, V> {
    /// Names the memo in costs (`costs::span`, one per computation) and failures.
    name: &'static str,
    /// The answers the writer and every view may take.
    entries: Mutex<Entries<K, V>>,
    /// The answers computed inside debug checks (`costs::pausing`), read only there: a check
    /// spares the measured code no run, yet a check reading a memo many times over (a chain of
    /// memos each reading the one above) computes each answer once.
    checking: Mutex<Entries<K, V>>,
    /// The newest view's answers valid there alone (a computation that read a stamp newer than
    /// the view's horizon), by the view's id: checked by their spans alone, dropped once a
    /// newer view keeps one.
    slot: Mutex<Option<Slot<K, V>>>,
}

/// A view's id and the answers valid at it alone (`Memo::slot`).
type Slot<K, V> = (u64, HashMap<K, Entry<V>>);

/// A memo's table of answers, and how many its last sweep kept.
struct Entries<K, V> {
    map: HashMap<K, Entry<V>>,
    kept: usize,
}

impl<K, V> Default for Entries<K, V> {
    fn default() -> Self {
        Entries { map: HashMap::new(), kept: 0 }
    }
}

/// A kept answer that hits (`Memo::kept`): what it read, the times it holds over, and whether
/// to compare it with a fresh run.
struct Hit<V> {
    value: V,
    deps: Arc<[Dep]>,
    spans: Box<[Span]>,
    check: bool,
}

/// A memo checks every entry and drops those that no longer hold when it has grown to `SWEEP`
/// times what the last check kept. Performance switch: at 1 every new entry checks them all;
/// at infinity an answer nobody asks for again is never dropped.
const SWEEP: usize = 2;

/// An entry a writer held (`Memo::held`): `Memo::amend` patches that entry alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Generation(u64);

impl<K, V> std::ops::Deref for Memo<K, V> {
    type Target = MemoTables<K, V>;
    fn deref(&self) -> &MemoTables<K, V> {
        &self.0
    }
}

impl<K, V> Memo<K, V> {
    /// The same memo: its tables shared (a committed view's, `Horizon`).
    pub fn share(&self) -> Self {
        Memo(self.0.clone())
    }
}

impl<K: Hash + Eq + Clone, V: Clone + PartialEq + std::fmt::Debug> Memo<K, V> {
    pub fn new(name: &'static str) -> Self {
        Memo(Arc::new(MemoTables { name, entries: Mutex::default(), checking: Mutex::default(), slot: Mutex::new(None) }))
    }

    /// The value of `f` for `k`: the one kept while nothing it read has changed.
    pub fn get(&self, k: &K, f: impl Fn() -> V) -> V {
        match Self::get_in(&mut &*self, |me| *me, k, |_| Ok::<V, std::convert::Infallible>(f())) {
            Ok(v) => v,
            Err(e) => match e {},
        }
    }

    /// `get` for a function that needs all of `ctx` and may fail (one running a transaction of
    /// the engine holding this memo, which `memo` finds in `ctx`). A failure is not kept.
    pub fn get_in<C, E>(ctx: &mut C, memo: impl Fn(&C) -> &Self, k: &K, f: impl Fn(&mut C) -> Result<V, E>) -> Result<V, E> {
        if let Some(h) = memo(ctx).kept(k) {
            Self::compare(ctx, &memo, h.check, &h.value, &f, "a read no stamp covers");
            depend(&h.deps, &h.spans);
            return Ok(h.value);
        }
        Self::run(ctx, &memo, k, &f)
    }

    /// Debug builds, when `check`: `value` is what `fresh` gives now (a fresh run that fails
    /// compares nothing). The run reads unrecorded, uncounted (`costs::paused`) and as a
    /// comparison (`comparing`).
    fn compare<C, E>(ctx: &mut C, memo: &impl Fn(&C) -> &Self, check: bool, value: &V, fresh: &impl Fn(&mut C) -> Result<V, E>, why: &str) {
        if !check {
            return;
        }
        if let Ok(fresh) = crate::costs::paused(|| unrecorded(|| comparing_run(|| fresh(ctx)))) {
            assert!(fresh == *value, "memo {}: kept {value:?}, a fresh run gives {fresh:?} ({why})", memo(ctx).name);
        }
    }

    /// `f` run and kept; inside a debug check (`costs::pausing`) kept for checks alone: what a
    /// check computed would spare the measured code a run, so the counts would follow the
    /// check's schedule.
    fn run<C, E>(ctx: &mut C, memo: &impl Fn(&C) -> &Self, k: &K, f: &impl Fn(&mut C) -> Result<V, E>) -> Result<V, E> {
        let _s = crate::costs::span(memo(ctx).name);
        let (value, deps, spans) = recorded(|| f(ctx));
        // what a failure read is read by whoever asked, too
        depend(&deps, &spans);
        let value = value?;
        memo(ctx).keep(k, &value, deps, spans);
        Ok(value)
    }

    /// The answer kept for `k` while it holds (inside a debug check, one kept for checks too),
    /// and which entry it is: read by a writer about to change what it was read from (`amend`)
    /// or to order its own computations. Nothing computing depends on it.
    pub fn held(&self, k: &K) -> Option<(V, Generation)> {
        let kept = |m: &Mutex<Entries<K, V>>| lock(m).map.get(k).filter(|e| e.hits(None)).map(|e| (e.value.clone(), Generation(e.generation)));
        kept(&self.entries).or_else(|| kept(&self.checking).filter(|_| crate::costs::pausing()))
    }

    /// Keeps `value` as `k`'s answer at the stamps of now, if `k`'s entry is still the one the
    /// writer held (`held`, which gave `g`). For a writer that held `k`'s answer, changed what
    /// it was read from and knows what a fresh run gives after that (a state decoded once and
    /// patched by each join costs the join, not the state). An entry kept since (a read
    /// computed one once the held one stopped holding) is left alone: what it read is not what
    /// the writer patched. An entry holding over a time interval goes instead: the interval a
    /// fresh run would hold over is not known. Debug builds compare it with a fresh run like
    /// any hit.
    pub fn amend(&self, k: &K, g: Generation, value: V) {
        let mut entries = lock(&self.entries);
        let Some(e) = entries.map.get_mut(k).filter(|e| e.generation == g.0) else { return };
        if !e.spans.is_empty() {
            entries.map.remove(k);
            return;
        }
        e.value = value;
        e.deps = e.deps.iter().map(|d| Dep { seen: lock(&d.table).stamp(d.key()), ..d.clone() }).collect();
        e.groups = groups(&e.deps);
        e.newest = e.deps.iter().map(|d| d.seen).max().unwrap_or(0);
    }

    /// The answer kept for `k` if it hits here (`Entry::hits`; at a view, else the view's own
    /// in the slot), what it read, and whether to compare it with a fresh run (debug builds,
    /// `Checks`).
    fn kept(&self, k: &K) -> Option<Hit<V>> {
        let view = reading();
        {
            let mut entries = lock(&self.entries);
            if let Some(e) = entries.map.get_mut(k).filter(|e| e.hits(view.as_deref())) {
                #[cfg(debug_assertions)]
                let check = e.checks.hit(&e.deps, &e.groups);
                #[cfg(not(debug_assertions))]
                let check = false;
                return Some(Hit { value: e.value.clone(), deps: e.deps.clone(), spans: e.spans.clone(), check });
            }
        }
        if let Some(v) = &view {
            let slot = lock(&self.slot);
            if let Some(e) = slot.as_ref().filter(|(id, _)| *id == v.id).and_then(|(_, m)| m.get(k)).filter(|e| spans_hold(&e.spans)) {
                return Some(Hit { value: e.value.clone(), deps: e.deps.clone(), spans: e.spans.clone(), check: false });
            }
        }
        let checking = lock(&self.checking);
        let e = checking.map.get(k).filter(|e| crate::costs::pausing() && e.hits(view.as_deref()))?;
        Some(Hit { value: e.value.clone(), deps: e.deps.clone(), spans: e.spans.clone(), check: false })
    }

    /// Keeps `value` for `k`: in the shared table unless computed at a view over a stamp newer
    /// than the view's (then in the view's slot, valid there alone). A sweep drops entries
    /// whose reads moved, whatever the time: one holding over another interval may serve
    /// another judging time.
    fn keep(&self, k: &K, value: &V, deps: Arc<[Dep]>, spans: Box<[Span]>) {
        if let Some(v) = reading().filter(|v| deps.iter().any(|d| d.seen > v.h)) {
            if crate::costs::pausing() {
                return;
            }
            let mut slot = lock(&self.slot);
            if slot.as_ref().is_none_or(|(id, _)| *id < v.id) {
                *slot = Some((v.id, HashMap::new()));
            }
            // a view older than the slot's keeps nothing
            if let Some((_, m)) = slot.as_mut().filter(|(id, _)| *id == v.id) {
                m.insert(k.clone(), Entry::new(value.clone(), deps, spans, #[cfg(debug_assertions)] None));
            }
            return;
        }
        let table = if crate::costs::pausing() { &self.checking } else { &self.entries };
        let mut entries = lock(table);
        #[cfg(debug_assertions)]
        let was = entries.map.get(k).map(|e| e.checks);
        entries.map.insert(k.clone(), Entry::new(value.clone(), deps, spans, #[cfg(debug_assertions)] was));
        if entries.map.len() >= SWEEP.saturating_mul(entries.kept.max(1)) {
            entries.map.retain(|_, e| e.stamps_hold());
            entries.kept = entries.map.len();
        }
    }

    /// Entries held in the shared table (tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        lock(&self.entries).map.len()
    }
}

/// Inside a world copy (`crate::copying`) the copy keeps every answer, its reads moved to
/// the copy's tables, so it computes again exactly when the original would; outside one it
/// starts empty (its answers' reads are the original's).
impl<K: Hash + Eq + Clone, V: Clone> Clone for Memo<K, V> {
    fn clone(&self) -> Self {
        let entries = match crate::copying::in_copy() {
            true => {
                let e = lock(&self.entries);
                let map = e.map.iter().map(|(k, e)| (k.clone(), Entry { deps: e.deps.iter().map(|d| Dep { table: copied(&d.table), ..d.clone() }).collect(), spans: e.spans.iter().map(Span::copied).collect(), ..e.clone() })).collect();
                Entries { map, kept: e.kept }
            }
            false => Entries::default(),
        };
        Memo(Arc::new(MemoTables { name: self.name, entries: Mutex::new(entries), checking: Mutex::default(), slot: Mutex::new(None) }))
    }
}

/// A map outside the engine's indexes whose reads and writes are stamped (`Core::link_keys`).
#[derive(Debug)]
pub struct Stamped<K, V> {
    map: BTreeMap<K, V>,
    stamps: Stamps,
}

impl<K, V> Default for Stamped<K, V> {
    fn default() -> Self {
        Stamped { map: BTreeMap::new(), stamps: Stamps::of::<Self>() }
    }
}

impl<K: Ord + Clone, V: Clone> Clone for Stamped<K, V> {
    fn clone(&self) -> Self {
        Stamped { map: self.map.clone(), stamps: self.stamps.clone() }
    }
}

impl<K, V> Deref for Stamped<K, V> {
    type Target = BTreeMap<K, V>;
    fn deref(&self) -> &BTreeMap<K, V> {
        self.stamps.read_all();
        &self.map
    }
}

impl<'a, K, V> IntoIterator for &'a Stamped<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter = std::collections::btree_map::Iter<'a, K, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.stamps.read_all();
        self.map.iter()
    }
}

impl<K: Ord + Hash, V> Stamped<K, V> {
    /// An empty map whose stamps are named `name` (what `Effects` reports a key due by).
    pub fn named(name: &'static str) -> Self {
        Stamped { map: BTreeMap::new(), stamps: Stamps::named(name) }
    }
    pub fn get<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
    {
        self.stamps.read(k);
        self.map.get(k)
    }
    pub fn contains_key<Q: Ord + Hash + ?Sized>(&self, k: &Q) -> bool
    where
        K: Borrow<Q>,
    {
        self.stamps.read(k);
        self.map.contains_key(k)
    }
    /// Sets `k` to `v`; a value equal to the one there changes nothing and stamps nothing.
    pub fn insert(&mut self, k: K, v: V) -> Option<V>
    where
        V: PartialEq,
    {
        match self.map.entry(k) {
            std::collections::btree_map::Entry::Occupied(mut e) => {
                if *e.get() != v {
                    self.stamps.wrote(e.key(), true);
                }
                Some(e.insert(v))
            }
            std::collections::btree_map::Entry::Vacant(e) => {
                self.stamps.wrote(e.key(), true);
                e.insert(v);
                None
            }
        }
    }
    /// Sets `k` to `v`, stamped whether or not it differs: `insert` for a value that cannot be
    /// compared (one holding secrets).
    pub fn replace(&mut self, k: K, v: V) -> Option<V> {
        self.stamps.wrote(&k, true);
        self.map.insert(k, v)
    }
    /// Removes `k`; a removal of an absent key changes nothing and stamps nothing (it would
    /// move the stamp of every absent key of its bucket).
    pub fn remove(&mut self, k: &K) -> Option<V> {
        let v = self.map.remove(k);
        if v.is_some() {
            self.stamps.wrote(k, false);
        }
        v
    }
    /// Sets `k` to what `f` makes of its value, handed over owned (`None`: absent, removed): an
    /// edit in place, stamped as an insert, never a removal and an insert (which would move the
    /// stamp of every absent key of `k`'s bucket); absent before and after stamps nothing. `f`
    /// holds the only copy, so a shared value (`Arc::make_mut`) is edited, not copied.
    pub fn update(&mut self, k: K, f: impl FnOnce(Option<V>) -> Option<V>) {
        let was = self.map.remove(&k);
        let had = was.is_some();
        match f(was) {
            Some(v) => {
                self.replace(k, v);
            }
            None if had => self.stamps.wrote(&k, false),
            None => {}
        }
    }
}

impl<K: Ord + Hash + Clone + Send + Sync + 'static, V> Stamped<K, V> {
    /// `update`, giving a key absent before to the `feed`.
    pub fn update_fed(&mut self, k: K, f: impl FnOnce(Option<V>) -> Option<V>) {
        let was = self.map.remove(&k);
        let had = was.is_some();
        match f(was) {
            Some(v) => {
                self.stamps.wrote_added(&k, true, !had);
                self.map.insert(k, v);
            }
            None if had => self.stamps.wrote(&k, false),
            None => {}
        }
    }
    /// A reader's cursor over the keys `update_fed` adds from now on (`Feed`).
    pub fn feed(&self) -> Feed<K> {
        self.stamps.feed()
    }
    /// `remove`, giving the key removed to the `removals`.
    pub fn remove_fed(&mut self, k: &K) -> Option<V> {
        let v = self.map.remove(k);
        if v.is_some() {
            self.stamps.wrote_removed(k);
        }
        v
    }
    /// A reader's cursor over the keys `remove_fed` removes from now on (`Removals`).
    pub fn removals(&self) -> Removals<K> {
        self.stamps.removals()
    }
}

/// A time base (the engine's wall time, sync's monotonic clock) whose readers say how long their
/// answer holds. It holds the writer's time, which only the writer sets (`set`); a read judges
/// at a time of its own over it (`judging`), seen by every read of the clock on its thread. A
/// derivation keeps the interval of times its answer holds over (`Span`), and a hit needs the
/// judging time inside it: `reached(t)` holds on its side of `t`; a time read bounded until `t`
/// (`until`, `at`, `bound`) from the time read to `t`; one read whole (`now`) at that time alone.
/// So nothing is stamped as time passes, nothing a read does writes the clock, and a time set
/// back needs no case of its own.
pub struct Clock(Arc<ClockCell>);

/// A `Clock`'s state, shared with the spans of what read it.
struct ClockCell {
    /// The writer's time.
    now: AtomicU64,
    /// The interval ends ahead of followed keys (`Effects` settles): when the writer's time
    /// next moves something it acts on (`next`).
    wakes: Mutex<std::collections::BTreeSet<u64>>,
}

impl ClockCell {
    fn new(now: u64, wakes: std::collections::BTreeSet<u64>) -> ClockCell {
        ClockCell { now: AtomicU64::new(now), wakes: Mutex::new(wakes) }
    }

    fn copy(&self) -> ClockCell {
        ClockCell::new(self.now.load(Ordering::Acquire), lock(&self.wakes).clone())
    }
}

thread_local! {
    /// The judging times scoped on this thread (`Clock::judging`), by clock address, innermost
    /// last.
    static JUDGING: RefCell<Vec<(usize, u64)>> = const { RefCell::new(Vec::new()) };
}

/// The time clock `c` is judged at on this thread: a scoped time, else the writer's.
fn judged(c: &Arc<ClockCell>) -> u64 {
    let p = Arc::as_ptr(c) as usize;
    JUDGING.with(|j| j.borrow().iter().rev().find(|(x, _)| *x == p).map(|(_, t)| *t)).unwrap_or_else(|| c.now.load(Ordering::Acquire))
}

/// A clock of the world being copied (`crate::copying`), as `copied` gives a table.
fn copied_clock(c: &Arc<ClockCell>) -> Arc<ClockCell> {
    match crate::copying::in_copy() {
        true => crate::copying::remap(c, |c| c.copy()),
        false => c.clone(),
    }
}

/// The times a derivation's answer holds over on one clock it read: `from <= t < end()`.
#[derive(Clone)]
struct Span {
    clock: Arc<ClockCell>,
    from: u64,
    /// The earliest deadline it read (`until`, `reached`): where a follower's wake goes.
    to: u64,
    /// It read the time whole (`Clock::now`): it holds at `from` alone, and any move of the
    /// time is due without a wake, as it was before intervals.
    whole: bool,
}

impl Span {
    /// The end of the times it holds over.
    fn end(&self) -> u64 {
        match self.whole {
            true => self.to.min(self.from.saturating_add(1)),
            false => self.to,
        }
    }

    /// Whether the time this thread judges the clock at is inside.
    fn holds(&self) -> bool {
        let t = judged(&self.clock);
        self.from <= t && t < self.end()
    }

    fn same_clock(&self, o: &Span) -> bool {
        Arc::ptr_eq(&self.clock, &o.clock)
    }

    /// The span as a copy holds it (`copied_clock`).
    fn copied(&self) -> Span {
        Span { clock: copied_clock(&self.clock), ..self.clone() }
    }
}

/// Whether every span holds at this thread's judging times.
fn spans_hold(s: &[Span]) -> bool {
    s.iter().all(Span::holds)
}

/// Whether a cutoff row refreshed to the same value, its spans from `old` to `now`, writes its
/// stamp: unless `now` only starts later than `old` on some clocks (the same clocks, the same
/// ends). Such a row narrows in place: every read of a row checks the row's interval at its
/// judging time (`Lazy::row_holds`), and a view's row is still its own (narrower than at the
/// view, the same value). Any other change of interval writes: a follower wakes at the end it
/// copied, and a read at an older view must not take an interval its view's row did not hold.
fn row_moves(old: &[Span], now: &[Span]) -> bool {
    old.len() != now.len() || now.iter().any(|n| !old.iter().any(|o| o.same_clock(n) && o.whole == n.whole && o.end() == n.end() && o.from <= n.from))
}

/// Whether a row kept in place from spans `old` to `now` (`row_moves` false) starts later on
/// some clock: it narrowed, and a reader copied the old start (`Logged::Narrowed`).
fn starts_later(old: &[Span], now: &[Span]) -> bool {
    now.iter().any(|n| old.iter().any(|o| o.same_clock(n) && o.from < n.from))
}

/// The memo computing on this thread, if any, holds only from `from` to `to` on clock `c`
/// (`whole`: at `from` alone).
fn record_span(c: &Arc<ClockCell>, from: u64, to: u64, whole: bool) {
    if RECORDING.load(Ordering::Relaxed) == 0 {
        return;
    }
    let s = Span { clock: c.clone(), from, to, whole };
    FRAMES.with(|f| {
        if let Some(top) = f.borrow_mut().last_mut() {
            top.narrow(s);
        }
    });
}

/// The memo computing on this thread, if any, holds only over `spans` too (it read an answer
/// holding over them).
fn depend_spans(spans: &[Span]) {
    if spans.is_empty() || RECORDING.load(Ordering::Relaxed) == 0 {
        return;
    }
    FRAMES.with(|f| {
        if let Some(top) = f.borrow_mut().last_mut() {
            for s in spans {
                top.narrow(s.clone());
            }
        }
    });
}

impl Default for Clock {
    fn default() -> Clock {
        Clock(Arc::new(ClockCell::new(0, Default::default())))
    }
}

/// A clock of its own at the same time; inside a world copy, the copy's one clock for it, so
/// the copied memos' spans read the copy's time.
impl Clone for Clock {
    fn clone(&self) -> Clock {
        match crate::copying::in_copy() {
            true => Clock(copied_clock(&self.0)),
            false => Clock(Arc::new(self.0.copy())),
        }
    }
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clock").field("now", &self.0.now.load(Ordering::Acquire)).finish()
    }
}

impl Clock {
    /// The same clock (a committed view's): what reads it shares its spans and the writer's time.
    pub fn share(&self) -> Clock {
        Clock(self.0.clone())
    }

    /// The writer's time (what `set` last set), read by no derivation: a committed view's floor
    /// for the time its reads judge at.
    pub fn writer(&self) -> u64 {
        self.0.now.load(Ordering::Acquire)
    }

    /// Judges this clock at `t` on this thread while the guard lives: a read's own time, which
    /// nothing it does moves.
    pub fn judging(&self, t: u64) -> Judging {
        JUDGING.with(|j| j.borrow_mut().push((Arc::as_ptr(&self.0) as usize, t)));
        Judging(std::marker::PhantomData)
    }

    /// The judging time, for a reader whose answer holds until `t` (`None`: at every later
    /// time). A `t` already reached bounds nothing.
    pub fn until(&self, t: Option<u64>) -> u64 {
        let now = judged(&self.0);
        let to = t.filter(|t| *t > now).unwrap_or(u64::MAX);
        record_span(&self.0, now, to, false);
        now
    }

    /// Whether the judging time is at or past `t`, for a reader whose answer turns there: it
    /// holds on that side of `t`, at every time.
    pub fn reached(&self, t: u64) -> bool {
        let now = judged(&self.0);
        match now >= t {
            true => record_span(&self.0, t, u64::MAX, false),
            false => record_span(&self.0, 0, t, false),
        }
        now >= t
    }

    /// The judging time, for a reader that judges by it: inside a memo or `Effects` settle
    /// computing (`computing`), the time as a bound held over its frame reads it (`bound`,
    /// `at`: the answer holds until that deadline), else a read of that time alone: an answer
    /// that bounds nothing holds at no other time. A memo computing inside a bound opens a
    /// frame of its own, bounded by nothing.
    pub fn now(&self) -> u64 {
        let now = judged(&self.0);
        if computing() && !FRAMES.with(|fr| fr.borrow().last().is_some_and(|f| f.bounded > 0)) {
            record_span(&self.0, now, u64::MAX, true);
        }
        now
    }

    /// Reads the clock up to the deadline `f` gives from the time (`until`) and, while the
    /// guard lives, has the frame computing read the time as holding until then (`now`): for a
    /// judgement whose every time-relative read holds until that deadline.
    pub fn bound(&self, f: impl FnOnce(u64) -> Option<u64>) -> Bound {
        self.until(f(judged(&self.0)));
        Bound::hold()
    }

    /// `f`'s answer at the time, for a reader whose answer holds until the time `f` gives with
    /// it (`None`: at every later time): `until` of that; the time `f` reads inside (`now`) is
    /// the one it is given.
    pub fn at<T>(&self, f: impl FnOnce(u64) -> (T, Option<u64>)) -> T {
        let held = Bound::hold();
        let (out, t) = f(judged(&self.0));
        drop(held);
        self.until(t);
        out
    }

    /// The earliest interval end of a followed key ahead of the writer's time (`Effects`
    /// registers them as it settles; a memo registers none): when a driver next sets the
    /// clock to move something. A key re-settled or unfollowed since leaves a wake that moves
    /// nothing. The writer's, as `set` is (`&mut`): a reader holding the clock shared cannot
    /// read the wake list, which no span records.
    pub fn next_wake(&mut self) -> Option<u64> {
        let now = self.0.now.load(Ordering::Acquire);
        lock(&self.0.wakes).range(now.saturating_add(1)..).next().copied()
    }

    /// The writer's time is `now`. Wakes passed go.
    pub fn set(&mut self, now: u64) {
        self.0.now.store(now, Ordering::Release);
        let mut w = lock(&self.0.wakes);
        let later = w.split_off(&now.saturating_add(1));
        *w = later;
    }
}

/// A judging time scoped on this thread (`Clock::judging`), until dropped.
pub struct Judging(std::marker::PhantomData<*const ()>);

impl Drop for Judging {
    fn drop(&mut self) {
        JUDGING.with(|j| j.borrow_mut().pop());
    }
}

/// A `Clock` bound over the frame computing when it was made (`Clock::bound`): the frame's
/// reads of the time hold to it while the guard lives.
pub struct Bound(Option<usize>);

impl Bound {
    fn hold() -> Bound {
        if !computing() {
            return Bound(None);
        }
        Bound(FRAMES.with(|fr| {
            let mut fr = fr.borrow_mut();
            let i = fr.len().checked_sub(1)?;
            let f = fr.get_mut(i)?;
            f.bounded += 1;
            Some(i)
        }))
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        if let Some(i) = self.0 {
            FRAMES.with(|fr| {
                if let Some(f) = fr.borrow_mut().get_mut(i) {
                    f.bounded = f.bounded.saturating_sub(1);
                }
            });
        }
    }
}

/// A set outside the engine's indexes whose reads and writes are stamped (node-sync's state).
#[derive(Clone, Debug)]
pub struct StampedSet<T> {
    set: std::collections::BTreeSet<T>,
    stamps: Stamps,
}

impl<T> Default for StampedSet<T> {
    fn default() -> Self {
        StampedSet { set: Default::default(), stamps: Stamps::of::<Self>() }
    }
}

impl<T> Deref for StampedSet<T> {
    type Target = std::collections::BTreeSet<T>;
    fn deref(&self) -> &std::collections::BTreeSet<T> {
        self.stamps.read_all();
        &self.set
    }
}

impl<T: Ord + Hash + Clone + Send + Sync + 'static> StampedSet<T> {
    pub fn contains(&self, t: &T) -> bool {
        self.stamps.read(t);
        self.set.contains(t)
    }
    /// Adds `t`; one already there changes nothing, so it moves nothing.
    pub fn insert(&mut self, t: T) -> bool {
        let added = self.set.insert(t.clone());
        if added {
            self.stamps.wrote_added(&t, true, true);
        }
        added
    }
    /// A reader's cursor over the items inserted from now on (`Feed`).
    pub fn feed(&self) -> Feed<T> {
        self.stamps.feed()
    }
    /// Removes `t`; one not there changes nothing, so it moves nothing.
    pub fn remove(&mut self, t: &T) -> bool {
        let removed = self.set.remove(t);
        if removed {
            self.stamps.wrote_removed(t);
        }
        removed
    }
    /// A reader's cursor over the items removed from now on (`Removals`).
    pub fn removals(&self) -> Removals<T> {
        self.stamps.removals()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn runs(name: &'static str) -> u64 {
        costs_of([name])[0]
    }

    /// Runs of each of the spans `names` since the last `costs::take`.
    fn costs_of<const N: usize>(names: [&str; N]) -> [u64; N] {
        let c = crate::costs::take();
        names.map(|name| c.iter().filter(|x| x.0 == name).map(|x| x.2).sum())
    }

    // notes/engine.md, Stamps. A scan outside any computation on this
    // thread registers no prefix while a memo computes on another: a later write under it
    // stamps the key alone, as with nothing running elsewhere (a node's work is its own).
    #[test]
    fn another_threads_computation_registers_no_prefix_here() {
        let s = Stamps::default();
        let gate = Arc::new(std::sync::Barrier::new(2));
        let g = gate.clone();
        let other = std::thread::spawn(move || {
            recorded_frame(|| {
                g.wait();
                g.wait();
            });
        });
        gate.wait();
        s.read_prefix(b"ab");
        let before = WRITES_HERE.get();
        s.wrote_bytes(b"abc", true);
        let logged = WRITES_HERE.get() - before;
        gate.wait();
        other.join().unwrap();
        assert_eq!(logged, 1, "the key's write alone");
    }

    // notes/test-harnesses.md, Debug checks. An answer computed inside a
    // debug check (`costs::paused`) is not kept: the measured code's later ask runs it, so its
    // counts never follow when a check ran.
    #[test]
    fn a_debug_checks_answer_spares_no_later_run() {
        let m: Stamped<u8, u8> = Stamped::default();
        let memo: Memo<u8, Option<u8>> = Memo::new("test memo");
        crate::costs::take();
        assert_eq!(crate::costs::paused(|| memo.get(&1, || m.get(&1).copied())), None);
        assert_eq!(memo.get(&1, || m.get(&1).copied()), None);
        assert_eq!(runs("test memo"), 1, "the measured ask ran it");
    }

    // notes/test-harnesses.md, Debug checks. Inside debug checks an answer
    // is kept for checks: a check asking a chain of memos many times computes each once.
    #[test]
    fn a_debug_checks_answer_serves_later_checks() {
        let m: Stamped<u8, u8> = Stamped::default();
        let memo: Memo<u8, Option<u8>> = Memo::new("test memo");
        let n = Cell::new(0);
        let f = || {
            n.set(n.get() + 1);
            m.get(&1).copied()
        };
        crate::costs::paused(|| memo.get(&1, f));
        crate::costs::paused(|| memo.get(&1, f));
        assert_eq!(n.get(), 1, "the second check's ask is a hit");
    }

    // notes/engine.md, Derived values. A read kept is 32 bytes: every
    // memo entry, followed key and cutoff row keeps one per read for the life of what it follows.
    #[test]
    fn a_dep_is_32_bytes() {
        assert_eq!(std::mem::size_of::<Dep>(), 32);
    }

    // notes/engine.md, Derived values. A memo runs again exactly when
    // something it read changed: a key it read, present or absent, or any key of a container it
    // walked; a write back to an earlier value counts as a change; another key's write does not.
    #[test]
    fn a_memo_runs_again_only_when_what_it_read_changed() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut s: StampedSet<u8> = StampedSet::default();
        let memo: Memo<u8, Option<u8>> = Memo::new("test memo");
        let ask = |m: &Stamped<u8, u8>, k: u8| memo.get(&k, || m.get(&k).copied());
        m.insert(1, 10);
        crate::costs::take();
        assert_eq!(ask(&m, 1), Some(10));
        assert_eq!(ask(&m, 2), None);
        assert_eq!(runs("test memo"), 2);
        assert_eq!((ask(&m, 1), ask(&m, 2)), (Some(10), None));
        assert_eq!(runs("test memo"), 0, "asked again, nothing changed");
        m.insert(3, 30);
        s.insert(1);
        assert_eq!((ask(&m, 1), ask(&m, 2)), (Some(10), None));
        assert_eq!(runs("test memo"), 0, "another key and another container changed");
        m.insert(2, 20);
        assert_eq!((ask(&m, 1), ask(&m, 2)), (Some(10), Some(20)));
        assert_eq!(runs("test memo"), 1, "an absent key read came");
        m.insert(1, 11);
        assert_eq!(ask(&m, 1), Some(11));
        m.insert(1, 10);
        assert_eq!(ask(&m, 1), Some(10));
        assert_eq!(runs("test memo"), 2, "a write and its write back each move the key");
        m.insert(1, 10);
        assert_eq!(ask(&m, 1), Some(10));
        assert_eq!(runs("test memo"), 0, "a write of the value there changes nothing");
        m.remove(&3);
        assert_eq!(ask(&m, 1), Some(10));
        assert_eq!(runs("test memo"), 0, "another key left");
        // a walk reads the whole container
        let count: Memo<(), usize> = Memo::new("test count");
        let n = |s: &StampedSet<u8>| count.get(&(), || s.len());
        assert_eq!((n(&s), n(&s)), (1, 1));
        assert_eq!(runs("test count"), 1);
        s.insert(2);
        assert_eq!(n(&s), 2);
        assert_eq!(runs("test count"), 1);
        // a set's insert of an item there, or removal of one not there, changes nothing
        let has: Memo<u8, bool> = Memo::new("test has");
        let ask_s = |s: &StampedSet<u8>, k: u8| has.get(&k, || s.contains(&k));
        assert_eq!((ask_s(&s, 1), ask_s(&s, 9), n(&s)), (true, false, 2));
        assert_eq!(runs("test has"), 2);
        crate::costs::take();
        for k in 10..250 {
            s.insert(1);
            s.remove(&k);
        }
        assert_eq!((ask_s(&s, 1), ask_s(&s, 9), n(&s)), (true, false, 2));
        assert_eq!(runs("test has") + runs("test count"), 0, "no-op inserts and removals");
    }

    // `Undoable`. An undone stretch leaves every stamp of an undoable
    // container as it was: a memo kept from before (one key, the whole) holds through writes,
    // removals past a prune and a `wrote_all`, all undone, as does a memo computed inside the
    // stretch on a key it did not write; one that read a write of the stretch moves, and no
    // stamp made inside is given again. Kept, the stretch moves them as any write does.
    #[test]
    fn an_undone_stretch_moves_nothing_that_read_an_undoable_container() {
        let t = Stamps::named("test undoable").undoable();
        let one: Memo<u8, u8> = Memo::new("test one");
        let whole: Memo<(), u8> = Memo::new("test whole");
        let gone: Memo<u8, u8> = Memo::new("test gone");
        let ask = || (one.get(&1, || { t.read(&1u8); 1 }), whole.get(&(), || { t.read_all(); 0 }), gone.get(&7, || { t.read(&7u8); 7 }));
        t.wrote(&1u8, true);
        ask();
        crate::costs::take();
        let s = Undoable::start();
        let inner = one.get(&9, || { t.read(&9u8); 9 });
        t.wrote(&1u8, true);
        let moved = one.get(&2, || { t.read(&1u8); 2 });
        for k in 100u16..300 {
            t.wrote(&k, false);
        }
        t.wrote_all();
        undoing(|| {
            t.wrote_all();
        });
        s.end(true);
        assert_eq!((inner, moved), (9, 2));
        assert_eq!(costs_of(["test one", "test whole"]), [2, 0]);
        ask();
        one.get(&9, || 9);
        assert_eq!(costs_of(["test one", "test whole", "test gone"]), [0, 0, 0], "nothing kept from before or of an unwritten key moved");
        one.get(&2, || 2);
        assert_eq!(runs("test one"), 1, "a read of the stretch's own write moves");
        t.wrote(&5u8, true);
        one.get(&2, || 2);
        assert_eq!(runs("test one"), 0, "no stamp is given twice");
        let s = Undoable::start();
        t.wrote(&1u8, true);
        s.end(false);
        ask();
        assert_eq!(costs_of(["test one", "test whole"]), [1, 1], "kept");
    }

    // A hit looks up the keys an answer read only in containers
    // that changed since they last held; an unchanged one holds whole, a moved key in either
    // container runs it again, however often it was asked in between
    #[test]
    fn a_hit_looks_at_keys_only_where_their_container_moved() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut s: StampedSet<u8> = StampedSet::default();
        let memo: Memo<u8, (Option<u8>, bool)> = Memo::new("test pair");
        let ask = |m: &Stamped<u8, u8>, s: &StampedSet<u8>, k: u8| memo.get(&k, || (m.get(&k).copied(), s.contains(&k)));
        crate::costs::take();
        assert_eq!(ask(&m, &s, 1), (None, false));
        for (step, (mk, sk)) in [(Some(2), None), (None, Some(2)), (Some(2), Some(3)), (None, None)].into_iter().enumerate() {
            if let Some(k) = mk {
                m.insert(k, k);
            }
            if let Some(k) = sk {
                s.insert(k);
            }
            assert_eq!((ask(&m, &s, 1), ask(&m, &s, 1)), ((None, false), (None, false)));
            assert_eq!(runs("test pair"), u64::from(step == 0), "step {step}: only the first ask ran");
        }
        s.insert(1);
        assert_eq!(ask(&m, &s, 1), (None, true));
        m.insert(1, 7);
        assert_eq!((ask(&m, &s, 1), ask(&m, &s, 1)), ((Some(7), true), (Some(7), true)));
        assert_eq!(runs("test pair"), 2, "a key read moved in one container, then in the other");
    }

    // A count of follows is a function of the follower's history. A
    // fixed point (`Quiet`) breaks at any thread's write, so the follow runs; only this
    // thread's writes outside debug checks owe it (`holds_here`), so another thread's, or a
    // check's whose schedule other threads move, leave the count as it was.
    #[test]
    fn another_threads_write_runs_a_follow_but_owes_none() {
        let (mut quiet, mine) = (Quiet::default(), Stamps::default());
        let from = Quiet::begin();
        quiet.ended(from, true);
        // `holds` too, but for other tests' threads writing beside this one
        assert!(quiet.holds_here(true));
        std::thread::spawn(|| Stamps::default().wrote(&1u8, true)).join().unwrap();
        assert!(!quiet.holds(true), "any thread's write breaks the fixed point");
        assert!(quiet.holds_here(true), "another thread's write owes no follow");
        let from = Quiet::begin();
        quiet.ended(from, true);
        crate::costs::paused(|| mine.wrote(&3u8, true));
        assert!(!quiet.holds(true), "a debug check's write breaks the fixed point");
        assert!(quiet.holds_here(true), "a debug check's write owes no follow");
        mine.wrote(&1u8, true);
        assert!(!quiet.holds_here(true), "this thread's write owes one");
        let from = Quiet::begin();
        mine.wrote(&2u8, true);
        quiet.ended(from, true);
        assert!(!quiet.holds_here(true) && !quiet.holds(true), "a follow that wrote ends at no fixed point");
        assert!(!Quiet::default().holds_here(true) && !quiet.holds_here(false));
    }

    // A key present with no stamp of its own (there before the stamps
    // were, or since the container was stamped whole) is read at the absent stamp: its removal
    // moves what read it.
    #[test]
    fn removing_a_key_without_a_stamp_moves_its_readers() {
        let stamps = Stamps::default();
        let there = std::cell::Cell::new(true);
        stamps.wrote_all();
        let memo: Memo<u8, bool> = Memo::new("test unstamped");
        let ask = |stamps: &Stamps| {
            memo.get(&1, || {
                stamps.read(&1u8);
                there.get()
            })
        };
        assert!(ask(&stamps));
        there.set(false);
        stamps.wrote(&1u8, false);
        assert!(!ask(&stamps), "the removal of a key read without a stamp");
    }

    // A key read present with no stamp of its own (a store row there since
    // the open, or put back by an undo), then written and removed, never reads at the stamp its
    // first reader saw: that reader's answer moves, though one of another memo was asked between.
    #[test]
    fn a_key_read_unstamped_then_written_and_removed_moves_its_first_reader() {
        let stamps = Stamps::default();
        let value = std::cell::Cell::new(Some(1u8));
        let (first, between): (Memo<u8, Option<u8>>, Memo<u8, Option<u8>>) = (Memo::new("test first"), Memo::new("test between"));
        let ask = |m: &Memo<u8, Option<u8>>| {
            m.get(&1, || {
                stamps.read(&1u8);
                value.get()
            })
        };
        assert_eq!(ask(&first), Some(1));
        value.set(Some(2));
        stamps.wrote(&1u8, true);
        assert_eq!(ask(&between), Some(2));
        value.set(None);
        stamps.wrote(&1u8, false);
        assert_eq!(ask(&first), None, "removed: the answer read before the write moved");
        assert_eq!(ask(&between), None);
    }

    // A clock read whole holds its reader at that time alone; read until
    // `t`, from the time read up to `t` (not a millisecond before), so a move back before that
    // time moves it. A memo's reads register no wake.
    #[test]
    fn the_clock_moves_readers_whole_or_at_their_horizon() {
        let mut clock = Clock::default();
        clock.set(100);
        let (whole, until, ever): (Memo<(), u64>, Memo<(), u64>, Memo<(), u64>) = (Memo::new("test whole"), Memo::new("test until"), Memo::new("test ever"));
        let ask = |c: &Clock| (whole.get(&(), || c.now()), until.get(&(), || u64::from(c.until(Some(200)) >= 200)), ever.get(&(), || c.until(None).min(1)));
        let ran = || costs_of(["test whole", "test until", "test ever"]);
        crate::costs::take();
        assert_eq!(ask(&clock), (100, 0, 1));
        clock.set(199);
        assert_eq!(ask(&clock), (199, 0, 1), "before its horizon an `until` reader holds");
        assert_eq!(ran(), [2, 1, 1]);
        clock.set(200);
        assert_eq!(ask(&clock), (200, 1, 1), "at its horizon it moves");
        assert_eq!(ran(), [1, 1, 0]);
        clock.set(150);
        assert_eq!(ask(&clock), (150, 0, 1), "a move back moves the readers it leaves out");
        assert_eq!(ran(), [1, 1, 0]);
        assert_eq!(clock.next_wake(), None, "memos register no wake");
    }

    // notes/committed-views.md, Time is an input. A read judges at
    // its own time (`judging`) and writes nothing: an answer judged before an `until` misses
    // after it with no clock write, the writer's time and wakes stay as they were, and one
    // judged at an earlier time than the writer's sees that time.
    #[test]
    fn a_scoped_read_judges_at_its_own_time_and_writes_nothing() {
        let mut clock = Clock::default();
        clock.set(100);
        let until: Memo<(), bool> = Memo::new("test scoped until");
        let ask = |c: &Clock| until.get(&(), || c.until(Some(200)) >= 200);
        crate::costs::take();
        {
            let _j = clock.judging(150);
            assert!(!ask(&clock));
        }
        {
            let _j = clock.judging(250);
            assert!(ask(&clock), "past its `until`: a miss, though nothing was written");
        }
        assert_eq!(costs_of(["test scoped until"]), [2]);
        assert!(!ask(&clock), "the writer's time, still 100, judges before it");
        assert_eq!((clock.0.now.load(Ordering::Acquire), clock.next_wake()), (100, None), "nothing written");
        let _j = clock.judging(50);
        assert!(!ask(&clock), "an earlier time");
    }

    // A reader of a horizon already reached keeps its answer as the clock
    // moves on and moves when the clock goes back past it.
    #[test]
    fn a_reached_horizon_reader_moves_when_the_clock_goes_back() {
        let mut clock = Clock::default();
        clock.set(100);
        let (past, now): (Memo<(), u64>, Memo<(), u64>) = (Memo::new("test past"), Memo::new("test now"));
        let ask = |c: &Clock| (past.get(&(), || u64::from(c.reached(50))), now.get(&(), || u64::from(c.until(Some(100)) >= 100)));
        let ran = || costs_of(["test past", "test now"]);
        crate::costs::take();
        assert_eq!(ask(&clock), (1, 1));
        clock.set(300);
        assert_eq!(ask(&clock), (1, 1), "a forward move keeps a reached answer");
        assert_eq!(ran(), [1, 1]);
        clock.set(40);
        assert_eq!(ask(&clock), (0, 0), "a move back moves it");
        assert_eq!(ran(), [1, 1]);
        clock.set(50);
        assert_eq!(ask(&clock), (1, 0));
        clock.set(100);
        assert_eq!(ask(&clock), (1, 1));
        assert_eq!(ran(), [1, 1]);
    }

    // Debug builds compare a hit with a fresh run at the 1st, 4th, 16th,
    // ... hit after a change of a container it read, and at hits 16, 256, ... (`Checks`): a read
    // made without its stamp (`hidden`) is found once a container it read changes, and once the
    // answer is asked often while nothing it read changes.
    #[cfg(debug_assertions)]
    #[test]
    fn a_hit_is_compared_after_what_it_read_changed() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 1);
        let hidden = Cell::new(0u8);
        let memo: Memo<u8, u8> = Memo::new("test compared");
        // whether the comparison failed
        let ask = |m: &Stamped<u8, u8>| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| memo.get(&1, || m.get(&1).copied().unwrap_or(0) + hidden.get()))).is_err();
        assert!(!ask(&m));
        hidden.set(1);
        assert!(!ask(&m), "nothing it read changed: not compared");
        m.insert(2, 2);
        assert!(ask(&m), "another key of a container it read changed: compared");
        hidden.set(0);
        assert!(!ask(&m));
        hidden.set(1);
        let failed: Vec<bool> = (3..6).map(|v| {
            m.insert(2, v);
            ask(&m)
        }).collect();
        assert_eq!(failed, [false, false, true], "compared at the 4th hit after a change");
        let failed: Vec<bool> = (7..=16).map(|_| ask(&m)).collect();
        assert_eq!(failed, [false, false, false, false, false, false, false, false, false, true], "compared at its 16th hit, nothing it read changed");
    }

    // The schedules count a key's hits over its answers (`Checks`): a key computed again before
    // each hit after a change is compared at the key's 1st, 4th, 16th such hit, not at each
    // answer's first, so its comparisons do not double its runs.
    #[cfg(debug_assertions)]
    #[test]
    fn a_key_computed_again_is_compared_by_its_own_counts() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let hidden = Cell::new(0u8);
        let memo: Memo<u8, u8> = Memo::new("test recomputed");
        let ask = |m: &Stamped<u8, u8>| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| memo.get(&1, || m.get(&1).copied().unwrap_or(0) + hidden.get()))).is_err();
        let compared: Vec<u8> = (1..=16u8).filter(|&i| {
            m.insert(1, i);
            hidden.set(0);
            assert!(!ask(&m), "a run compares nothing");
            hidden.set(1);
            m.insert(2, i);
            ask(&m)
        }).collect();
        assert_eq!(compared, [1, 4, 16]);
    }

    // A memo read inside another passes on what it read; a container
    // dropped holds nothing that read it; a memo drops answers that no longer hold as it grows.
    #[test]
    fn memos_nest_and_forget() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 1);
        let inner: Memo<u8, u8> = Memo::new("test inner");
        let outer: Memo<u8, u8> = Memo::new("test outer");
        let ask = |m: &Stamped<u8, u8>| outer.get(&1, || inner.get(&1, || m.get(&1).copied().unwrap_or(0)) + 1);
        crate::costs::take();
        assert_eq!((ask(&m), ask(&m)), (2, 2));
        assert_eq!((runs("test outer"), ), (1, ));
        m.insert(1, 5);
        assert_eq!(ask(&m), 6);
        // the inner answer was kept when the outer one was asked again after a change elsewhere
        let mut other: Stamped<u8, u8> = Stamped::default();
        other.insert(1, 9);
        assert_eq!(ask(&m), 6);
        let fresh: Stamped<u8, u8> = Stamped::default();
        drop(m);
        assert_eq!(ask(&fresh), 1, "the container it read is gone");
        let grow: Memo<u8, u8> = Memo::new("test grow");
        let mut t: Stamped<u8, u8> = Stamped::default();
        for k in 0..100 {
            t.insert(k, k);
            grow.get(&k, || t.len() as u8);
        }
        assert!(grow.len() <= 2, "answers that no longer hold are dropped: {}", grow.len());
    }

    // notes/engine-verdicts.md (Memo's parts, ordered range stamps). A range read of an
    // ordered run moves with a write of a place inside it, its ends included, a place going
    // too, never with one outside it or in another run, whatever the range's alignment
    // (removal stamps unpruned: a prune moves buckets, amortized).
    #[test]
    fn a_range_read_moves_with_writes_inside_it_alone() {
        prune_removals(false);
        let stamps = Stamps::default();
        for (lo, hi) in [(0, 0), (0, 41), (5, 5), (3, 1000), (1 << 40, u64::MAX), (0, u64::MAX)] {
            let memo: Memo<u8, u8> = Memo::new("test range");
            let ask = || memo.get(&0, || {
                stamps.read_range(&1u8, lo, hi);
                0
            });
            ask();
            crate::costs::take();
            let outside = [lo.checked_sub(1), hi.checked_add(1)];
            for at in outside.into_iter().flatten() {
                stamps.wrote_at(&1u8, at, |_, _| false);
            }
            stamps.wrote_at(&2u8, lo, |_, _| true);
            ask();
            assert_eq!(runs("test range"), 0, "{lo}..={hi}: writes outside it");
            for (at, gone) in [(lo, false), (hi, false), (lo + (hi - lo) / 2, true)] {
                stamps.wrote_at(&1u8, at, |_, _| gone);
                ask();
                assert_eq!(runs("test range"), 1, "{lo}..={hi}: a write at {at}");
            }
        }
        prune_removals(true);
    }

    // notes/engine-verdicts.md (Memo's parts, ordered range stamps). A run whose places come
    // and go keeps stamps in proportion to the places it holds: a thousand places written and
    // gone leave what one place leaves.
    #[test]
    fn a_runs_stamps_follow_the_places_it_holds() {
        let stamps = Stamps::default();
        let places: std::collections::BTreeSet<u64> = (0..1000u64).map(|i| i * 7919 % 100_003).collect();
        let mut now = places.clone();
        for p in &places {
            stamps.wrote_at(&1u8, *p, |_, _| false);
        }
        let all = stamps.held();
        assert!(all > 1000, "a place stamps the intervals holding it: {all}");
        for p in places.iter().skip(1) {
            now.remove(p);
            stamps.wrote_at(&1u8, *p, |lo, hi| now.range(lo..=hi).next().is_none());
        }
        assert_eq!(stamps.held(), 65, "one place left");
    }

    // A scan of a prefix moves with a write or removal of any key under it
    // made after the scan, never with one elsewhere; a removal moves what read an absent key of
    // its bucket only.
    #[test]
    fn a_prefix_read_moves_with_keys_under_it() {
        let stamps = Stamps::default();
        let memo: Memo<u8, u8> = Memo::new("test prefix");
        let ask = |s: &Stamps| {
            memo.get(&0, || {
                s.read_prefix(b"ab");
                0
            })
        };
        crate::costs::take();
        stamps.wrote_bytes(b"abc", true);
        ask(&stamps);
        stamps.wrote_bytes(b"ac", true);
        stamps.wrote_bytes(b"a", true);
        ask(&stamps);
        assert_eq!(runs("test prefix"), 1, "keys elsewhere");
        stamps.wrote_bytes(b"abd", true);
        ask(&stamps);
        stamps.wrote_bytes(b"abc", false);
        ask(&stamps);
        assert_eq!(runs("test prefix"), 2, "a key under it came, one went");
        // a removal moves what read the key removed alone, whether it had a stamp of its own
        // or not; removals pruned past the bound move their buckets
        let absent: Memo<u64, bool> = Memo::new("test absent");
        let keys: Vec<u64> = (0..200).collect();
        for k in &keys {
            absent.get(k, || {
                stamps.read(k);
                false
            });
        }
        crate::costs::take();
        stamps.wrote(&7u64, true);
        stamps.wrote(&7u64, false);
        let ask = |stamps: &Stamps| {
            for k in &keys {
                absent.get(k, || {
                    stamps.read(k);
                    false
                });
            }
        };
        ask(&stamps);
        assert_eq!(runs("test absent"), 1, "written and removed again: its reader alone");
        stamps.wrote(&1000u64, false);
        ask(&stamps);
        assert_eq!(runs("test absent"), 0, "a key no one read removed");
        for k in 2000..2000 + ABSENT_BUCKETS as u64 {
            stamps.wrote(&k, false);
        }
        assert!(lock(&stamps.0).removed.len() <= ABSENT_BUCKETS, "removal stamps pruned");
        ask(&stamps);
        assert!(runs("test absent") > 0, "a prune moves the buckets");
    }

    // `Stamped::update` hands its value over owned: a shared value it
    // edits (`Arc::make_mut`) is edited in place, not copied whole at each edit.
    #[test]
    fn an_update_edits_a_shared_value_in_place() {
        let mut m: Stamped<u8, Arc<std::collections::BTreeSet<u8>>> = Stamped::default();
        let add = |x: u8| {
            move |s: Option<Arc<std::collections::BTreeSet<u8>>>| {
                let mut s = s.unwrap_or_default();
                Arc::make_mut(&mut s).insert(x);
                Some(s)
            }
        };
        m.update(1, add(1));
        let at = Arc::as_ptr(m.get(&1).unwrap());
        m.update(1, add(2));
        assert!(std::ptr::eq(at, Arc::as_ptr(m.get(&1).unwrap())), "edited in place");
        assert_eq!(m.get(&1).unwrap().len(), 2);
    }

    /// A view of nothing due, at the stamps of now.
    fn view() -> Arc<Horizon> {
        Horizon::publish(Due::default())
    }

    // notes/committed-views.md, Derived values at a view. A read at
    // a view takes the writer's answer whose reads are all older than the view, and never one
    // over a write after it: it computes its own, over the view's values.
    #[test]
    fn a_read_at_a_view_takes_only_answers_its_view_holds() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 10);
        m.insert(2, 20);
        let memo: Memo<u8, u8> = Memo::new("test view");
        // `at`: the view's values, read live for the stamps
        let ask = |m: &Stamped<u8, u8>, k: u8, at: Option<u8>| memo.get(&k, || at.unwrap_or(m.get(&k).copied().unwrap_or(0)));
        ask(&m, 1, None);
        let v = view();
        crate::costs::take();
        assert_eq!(v.read(|| ask(&m, 1, Some(10))), 10);
        assert_eq!(runs("test view"), 0, "its reads older than the view: a hit");
        m.insert(2, 21);
        assert_eq!(ask(&m, 2, None), 21);
        assert_eq!(v.read(|| ask(&m, 2, Some(20))), 20, "the writer's answer over a write after the view is not the view's");
        assert_eq!(runs("test view"), 2);
    }

    // notes/committed-views.md, Derived values at a view. What a
    // read at a view computes over a write after it is valid at that view alone: the writer
    // never takes it, the view's next read does, a newer view's does not.
    #[test]
    fn a_view_only_answer_stays_out_of_the_shared_table() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(3, 30);
        let memo: Memo<u8, u8> = Memo::new("test view only");
        let ask = |m: &Stamped<u8, u8>, at: Option<u8>| memo.get(&3, || at.unwrap_or(m.get(&3).copied().unwrap_or(0)));
        let v = view();
        m.insert(3, 31);
        crate::costs::take();
        assert_eq!(v.read(|| ask(&m, Some(30))), 30);
        assert_eq!(v.read(|| ask(&m, Some(30))), 30);
        assert_eq!(runs("test view only"), 1, "the view's own answer, kept for it");
        assert_eq!(ask(&m, None), 31, "the writer computes its own");
        assert_eq!(runs("test view only"), 1);
        let newer = view();
        assert_eq!(newer.read(|| ask(&m, Some(31))), 31);
        assert_eq!(runs("test view only"), 0, "a newer view takes the writer's");
    }

    // notes/committed-views.md, Derived values at a view. A writer's
    // `amend` patches only the entry it held: one kept since (a read's, once the held one
    // stopped holding at the writer's write) is left alone.
    #[test]
    fn amend_leaves_an_entry_kept_after_held() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        m.insert(1, 1);
        let memo: Memo<u8, u8> = Memo::new("test amend");
        let ask = |m: &Stamped<u8, u8>| memo.get(&1, || m.get(&1).copied().unwrap_or(0));
        ask(&m);
        let (_, g) = memo.held(&1).unwrap();
        m.insert(1, 2);
        let v = view();
        assert_eq!(v.read(|| ask(&m)), 2);
        memo.amend(&1, g, 99);
        assert_eq!(ask(&m), 2, "the read's entry stands");
        let (_, g) = memo.held(&1).unwrap();
        m.insert(1, 3);
        memo.amend(&1, g, 3);
        crate::costs::take();
        assert_eq!(ask(&m), 3);
        assert_eq!(runs("test amend"), 0, "the entry held is patched");
    }

    // `amend`: an entry holding over a time interval goes instead of taking the patched value,
    // the interval a fresh run would hold over not known.
    #[test]
    fn amend_drops_an_entry_holding_over_an_interval() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut c = Clock::default();
        c.set(50);
        m.insert(1, 5);
        let memo: Memo<u8, bool> = Memo::new("test amend timed");
        let ask = |m: &Stamped<u8, u8>, c: &Clock| {
            memo.get(&1, || {
                let end = 100 + 10 * u64::from(m.get(&1).copied().unwrap_or(0));
                c.at(|now| (now < end, Some(end)))
            })
        };
        assert!(ask(&m, &c));
        let (_, g) = memo.held(&1).unwrap();
        m.insert(1, 0);
        memo.amend(&1, g, true);
        c.set(120);
        assert!(!ask(&m, &c), "past the end the patched state holds to");
    }

    // `row_moves`: a row kept to the same value writes its stamp unless it only starts later
    // on the same clocks: a clock dropped, or a time read whole where it was bounded, writes.
    #[test]
    fn a_row_moves_unless_it_only_starts_later() {
        let (a, b) = (Clock::default(), Clock::default());
        let s = |c: &Clock, from, to, whole| Span { clock: c.0.clone(), from, to, whole };
        assert!(!row_moves(&[s(&a, 10, 50, false)], &[s(&a, 20, 50, false)]), "a later start");
        assert!(row_moves(&[s(&a, 10, 50, false), s(&b, 10, 50, false)], &[s(&a, 10, 50, false)]), "a clock dropped");
        assert!(row_moves(&[s(&a, 10, 11, false)], &[s(&a, 10, 11, true)]), "read whole");
        assert!(row_moves(&[s(&a, 10, 50, false), s(&b, 20, 60, false)], &[s(&a, 20, 60, false), s(&b, 20, 60, false)]), "a span matched only by another clock's");
    }

    // notes/committed-views.md, Derived values at a view. A prefix
    // first read takes the container's whole stamp: read at a view after a write under it, the
    // scan is the view's alone, not one the writer could take as current.
    #[test]
    fn a_prefix_first_read_after_a_write_under_it_is_view_only() {
        let s = Stamps::default();
        s.wrote_bytes(b"x", true);
        let v = view();
        s.wrote_bytes(b"abc", true);
        let memo: Memo<u8, u8> = Memo::new("test fresh prefix");
        v.read(|| {
            memo.get(&0, || {
                s.read_prefix(b"ab");
                0
            })
        });
        assert_eq!(memo.len(), 0, "kept for the view alone");
    }

    // notes/engine.md, Stamps. Over random writes, removals, opens
    // (`wrote_all`: rows present with no stamp of their own), undos (a row put back, stamped as a
    // removal) and whole moves of keys sharing two buckets, and a `Stamped` map's inserts, removals
    // (of absent keys too) and updates (a no-op, an edit, a removal) over the same keys: a key's
    // stamp equal at two times means its value is; each memo's answer, and each followed key not
    // due, is what a fresh read gives.
    #[test]
    fn stamps_hold_only_over_an_unchanged_value() {
        let keys: Vec<u8> = {
            let b = |x: &u8| bucket(hash(x));
            let (b0, b1) = (b(&0), b(&1));
            (0..=255u8).filter(|x| b(x) == b0 || b(x) == b1).take(6).collect()
        };
        for seed in 1..=300u64 {
            let mut rng = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
            let mut next = |n: u64| {
                rng ^= rng << 13;
                rng ^= rng >> 7;
                rng ^= rng << 17;
                rng % n
            };
            let stamps = Stamps::default();
            let rows: RefCell<HashMap<u8, u8>> = RefCell::default();
            let map: RefCell<Stamped<u8, u8>> = RefCell::default();
            type Both = (Option<u8>, Option<u8>);
            let memos: Vec<Memo<u8, Both>> = (0..3).map(|_| Memo::new("test random")).collect();
            let sum: Memo<(), u64> = Memo::new("test random sum");
            let mut effects: Effects<u8, Both> = Effects::new("test random effects");
            let fresh = |k: u8| (rows.borrow().get(&k).copied(), map.borrow().map.get(&k).copied());
            let read = |k: u8| {
                stamps.read(&k);
                (rows.borrow().get(&k).copied(), map.borrow().get(&k).copied())
            };
            let total = || rows.borrow().values().chain(map.borrow().map.values()).map(|v| u64::from(*v)).sum::<u64>();
            let mut seen: HashMap<u8, (u64, u64, Both)> = HashMap::new();
            // a follower that skips its follow at its fixed point (`Quiet`), with its values
            let (mut quiet, mut follower, mut held) = (Quiet::default(), Effects::<u8, Both>::new("test random quiet"), HashMap::new());
            for step in 0..150 {
                let k = keys[next(keys.len() as u64) as usize];
                let at = format!("seed {seed} step {step} key {k}");
                match next(13) {
                    0 | 1 => {
                        let v = next(3) as u8;
                        rows.borrow_mut().insert(k, v);
                        stamps.wrote(&k, true);
                    }
                    2 | 3 => {
                        rows.borrow_mut().remove(&k);
                        stamps.wrote(&k, false);
                    }
                    4 => stamps.wrote_all(),
                    5 => {
                        let v = next(3) as u8;
                        rows.borrow_mut().insert(k, v);
                        stamps.wrote(&k, false);
                    }
                    6 => stamps.moved(),
                    7 => {
                        let got = sum.get(&(), || {
                            stamps.read_all();
                            map.borrow().values().count();
                            total()
                        });
                        assert_eq!(got, total(), "{at}: whole");
                    }
                    9 => {
                        map.borrow_mut().insert(k, next(3) as u8);
                    }
                    10 => {
                        map.borrow_mut().remove(&k);
                    }
                    11 | 12 => {
                        let (op, v) = (next(4), next(3) as u8);
                        map.borrow_mut().update(k, |was| match op {
                            0 => was,
                            1 => Some(v),
                            2 => None,
                            _ => Some(was.unwrap_or(0).wrapping_add(1) % 3),
                        });
                    }
                    _ => {
                        let m = &memos[next(3) as usize];
                        assert_eq!(m.get(&k, || read(k)), fresh(k), "{at}: memo");
                        effects.want(k);
                        if next(2) == 0 {
                            follower.want(k);
                        }
                    }
                }
                if quiet.holds(follower.idle()) {
                    for (x, v) in &held {
                        assert_eq!(*v, fresh(*x), "{at}: quiet follower skipped over {x}'s change");
                    }
                } else {
                    let from = Quiet::begin();
                    for x in follower.due() {
                        let v = read(x);
                        follower.settle(&x, || read(x));
                        held.insert(x, v);
                    }
                    quiet.ended(from, true);
                }
                for x in &keys {
                    let (now, stamp, mstamp) = (fresh(*x), stamps.stamp(x), map.borrow().stamps.stamp(x));
                    if let Some((s, m, v)) = seen.insert(*x, (stamp, mstamp, now)) {
                        assert!(s != stamp || v.0 == now.0, "{at}: {x}'s stamp {stamp} held over {v:?} -> {now:?}");
                        assert!(m != mstamp || v.1 == now.1, "{at}: {x}'s map stamp {mstamp} held over {v:?} -> {now:?}");
                    }
                }
                let due = effects.due();
                for x in &keys {
                    if effects.wants(x) && !due.contains(x) {
                        let kept = effects.settled_value(x).then(|| effects.settle(x, || read(*x)));
                        assert_eq!(kept, Some(None), "{at}: followed {x} not due, yet its value moved");
                    }
                }
                for x in due {
                    effects.settle(&x, || read(x));
                }
            }
        }
    }
}
