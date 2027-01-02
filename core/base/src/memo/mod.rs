//! Derived values that depend on exactly what they read (notes/engine.md, Derived values).
//!
//! **The promise.** An answer given is the one a fresh computation would give on the state and at
//! the time it is asked at: in a transaction, on what that wrote so far; after one was undone, on
//! what was put back; at a view, on the view's state; after a failed read, on what is read now.
//! An act owed (`Verdicts`) is given while the held state, which its owner's acts alone move, is not as
//! its verdict says: until it is done, and again if that is undone. It may compute more often than it must, never answer wrong.
//!
//! **What carries it**, each in one place:
//! - *A stamp never comes back.* A change gives what it changed a stamp never given before, and
//!   undoing a change is one (`Undoable`). So a read holds while its stamp is the one it saw, and
//!   what was made on writes since undone holds nowhere.
//! - *A view takes nothing newer than itself* (`Entry::hits`, `Cutoff::row_at`): what anyone made
//!   on a transaction running has stamps past every view's `Horizon`.
//! - *An answer is kept by its reads, and one over a failed read has none* (`Frame::sound`).
//!
//! **The states**, and who moves each:
//! - A memo's answer is absent, kept (by whoever computed it: the writer, or a read at a view that
//!   saw nothing newer), or stale (by a write, for good) until it is replaced or swept. One that a
//!   view made on newer stamps is kept for that view alone.
//! - A followed key (`Effects`) is due (wanted, its last settle failed, a read of it written, its
//!   time over) or settled; its owner alone settles it, also by what a view gave (`put`).
//! - A `Cutoff`'s key has a row exactly while it is settled, and the writer alone writes one. While
//!   the key is due no reader of its row holds.
//! - A verdict (`Verdicts`) is open, given by each `due`, or agreed with; `due` alone moves it, and
//!   one agreed with in a stretch is open again once that is undone.
//!
//! `view_sim` holds all of it to a fresh computation.
//!
//! Every mutable fact a derivation may read sits in a container that stamps its changes
//! (`Stamps`: the store's rows (osis-store), the engine's indexes, perm and blob holds, `Stamped` maps, the
//! faces of `Faced` rows). A read through such a container while a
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
//! debug builds compare a hit with a fresh run to find a read that was missed (`Kind`).
//!
//! `Effects` turns the same reads into work in proportion to change: it follows keys whose
//! values an owner acts on and gives those whose reads were written since, from each container's
//! log of its writes; `Feed` is a reader's cursor over the keys a container added (`effects`).

use std::borrow::Borrow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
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
pub use effects::{Effects, Feed, Removals};
pub use verdicts::Verdicts;

/// Removal stamps a container keeps before any pruning (`Table::removed`). Performance switch: at 0
/// a container emptied key by key prunes at each removal; at infinity none is ever dropped.
const PRUNE_MIN: usize = 64;

/// The change stamps of one container: one per key with a stamp of its own, one for all the
/// others, one for the whole; and, while a reader holds a mark on it (`Effects`, `Feed`),
/// a log of its changes since the oldest mark.
#[derive(Clone, Debug)]
struct Table {
    /// The latest stamp it gave (`STAMPS`), so none is given twice and the log is ordered by
    /// it. Never goes back.
    seq: u64,
    /// The whole container's stamp: `seq` at its last change. Equal at two times, every stamp of
    /// the container is.
    ver: u64,
    /// The stamp of every key without one of its own: a key never written since the stamps were
    /// (absent, or present from before: an open, a `wrote_all`), or one whose removal stamp was
    /// pruned (`prune`), which moves it.
    absent: u64,
    /// `ver` at the last write or removal of each key, by the key's hash, and at the last write
    /// under each prefix read (`Stamps::read_prefix`). Two keys sharing a hash share a stamp: a
    /// write of one moves what read the other, never the reverse of that. A removed key keeps
    /// its stamp, so a removal moves what read that key alone.
    keys: HashMap<u64, u64, Ids>,
    /// The keys of `keys` stamped by a removal. Bounded by the keys stamped otherwise (at least
    /// `PRUNE_MIN`): past that they are pruned (`prune`), so the stamps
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
    /// Its container is put back by value when a stretch is undone (`Stamps::restored`).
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
    /// holds over (`None`: every row's).
    fn row_holds(&self, key: Option<u64>) -> bool;
}

/// The cutoff table `t`'s stamps lag, if any (`Lazy`).
fn lazy_of(t: &Arc<Mutex<Table>>) -> Option<Arc<dyn Lazy>> {
    lock(t).lazy.as_ref().and_then(Weak::upgrade)
}

/// A key itself, for who reads it from a log (`Feed`).
type AnyKey = Arc<dyn std::any::Any + Send + Sync>;

/// One change in a `Table`'s log.
#[derive(Clone)]
enum Logged {
    /// A key written or removed (`present`), by hash; the key itself when it was added through
    /// `Stamps::wrote_added` (`Feed`) or removed through `Stamps::wrote_removed` (`Removals`).
    Key { h: u64, present: bool, added: Option<AnyKey> },
    /// These keys' removal stamps were pruned (`Table::prune`): `Table::absent` moved.
    Pruned(Arc<[u64]>),
    /// The container changed but no key's value (`Stamps::moved`).
    Whole,
    /// The container changed in a way no key names (`Stamps::wrote_all`, a drop).
    All,
}

impl std::fmt::Debug for Logged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Logged::Key { h, present, added } => write!(f, "Key({h:x}, {present}, {})", added.is_some()),
            Logged::Pruned(hs) => write!(f, "Pruned({hs:x?})"),
            Logged::Whole => write!(f, "Whole"),
            Logged::All => write!(f, "All"),
        }
    }
}

impl Default for Table {
    #[track_caller]
    fn default() -> Table {
        Table { seq: 0, ver: 0, absent: 0, keys: HashMap::default(), removed: Default::default(), prefixes: BTreeMap::new(), log: Default::default(), marks: BTreeMap::new(), name: None, born: std::panic::Location::caller(), restored: false, lazy: None, stratum: None }
    }
}

impl Table {
    fn stamp(&self, key: Option<u64>) -> u64 {
        match key {
            None => self.ver,
            Some(h) => self.keys.get(&h).copied().unwrap_or(self.absent),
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
    fn wrote(&mut self, h: u64, present: bool, added: Option<AnyKey>) -> bool {
        let v = self.tick();
        self.log(Logged::Key { h, present, added });
        self.keys.insert(h, v);
        if present {
            self.removed.remove(&h);
            false
        } else {
            self.removed.insert(h) && self.removed.len() > (self.keys.len() - self.removed.len()).max(PRUNE_MIN)
        }
    }

    /// An undone stretch put back key `h` (`Undoable`): written again, whatever is there now, and
    /// given to a `Feed` (`key`), whose reader finds it there or not. Stamped as a removal is, so
    /// a key made and undone leaves no stamp for good.
    fn put_back(&mut self, h: u64, key: Option<AnyKey>) {
        let v = self.tick();
        self.log(Logged::Key { h, present: true, added: key });
        self.keys.insert(h, v);
        self.removed.insert(h);
    }

    /// Every key moves.
    fn wrote_all(&mut self) {
        self.absent = self.tick();
        self.keys.clear();
        self.removed.clear();
        self.log(Logged::All);
    }

    /// Drops every removal stamp: each key falls back to the stamp of keys without one, moved to
    /// now, so what read any of those moves. Amortized over the
    /// removals since the last prune, as many as the keys stamped otherwise.
    fn prune(&mut self) {
        self.absent = self.tick();
        let gone: Arc<[u64]> = std::mem::take(&mut self.removed).into_iter().collect();
        for h in &*gone {
            self.keys.remove(h);
        }
        self.log(Logged::Pruned(gone));
    }

    /// Logs change `e` at `ver`, while some reader holds a mark; counts it in `writes`.
    fn log(&mut self, e: Logged) {
        WRITES.fetch_add(1, Ordering::Relaxed);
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

/// Debug builds, by hand: `OSIS_MEMO_CHECK=N` has one in `N` hits, and one in `N` followed keys at each `due`, compared with a
/// fresh run besides what `Kind` picks (notes/test-harnesses.md, The comparisons).
#[cfg(debug_assertions)]
pub(crate) fn sampled() -> Option<u64> {
    static ENV: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *ENV.get_or_init(|| crate::testenv::u64_var("OSIS_MEMO_CHECK"))
}

/// Debug builds: one kind of derived value, by its name, and when a kept one is compared with a fresh run, to find a read
/// made without its stamp. Such a read shows only once what it read changed since the value was last known right (computed
/// or compared). Two sorts are counted apart: a container the value read has changed since (which finds a missed read whose
/// container, or another it reads, changes with it), and some other alone has (a container it reads nothing of, a field in
/// none). Of each sort the first kept value asked for is compared, then one for every `PER` computed. So each kind is compared
/// in every process that asks for a kept one, whatever ran before, and comparing costs a share of computing.
#[cfg(debug_assertions)]
#[derive(Debug)]
pub(crate) struct Kind {
    name: &'static str,
    /// Where one was first made.
    at: &'static std::panic::Location<'static>,
    runs: AtomicU64,
    /// Compared where a container it read had changed, and where none had.
    compared: [AtomicU64; 2],
}

/// Performance switch of debug builds (`Kind`): at 1 as much is compared as computed, at infinity one of a kind and sort.
#[cfg(debug_assertions)]
const PER: u64 = 256;

#[cfg(debug_assertions)]
#[allow(clippy::indexing_slicing)]
impl Kind {
    /// The one kind named `name`.
    #[track_caller]
    fn of(name: &'static str) -> &'static Kind {
        static KINDS: Mutex<BTreeMap<&'static str, &'static Kind>> = Mutex::new(BTreeMap::new());
        let at = std::panic::Location::caller();
        lock(&KINDS).entry(name).or_insert_with(|| Box::leak(Box::new(Kind { name, at, runs: AtomicU64::new(0), compared: Default::default() })))
    }

    /// Whether one more is to be compared, of those a container of whose reads changed (`near`) or of the others.
    fn wants(&self, near: bool) -> bool {
        self.compared[usize::from(!near)].load(Ordering::Relaxed) <= self.runs.load(Ordering::Relaxed) / PER
    }

    /// One was computed.
    fn ran(&self) {
        if self.runs.fetch_add(1, Ordering::Relaxed) == 0 {
            self.note("computed");
        }
    }

    /// One kept was what a fresh run gives.
    fn stood(&self, near: bool) {
        let before = self.compared.iter().map(|c| c.load(Ordering::Relaxed)).sum::<u64>();
        self.compared[usize::from(!near)].fetch_add(1, Ordering::Relaxed);
        if before == 0 {
            self.note("compared");
        }
    }

    /// Adds a line to this crate's file in the directory `OSIS_MEMO_KINDS`, if set (tools/memo_kinds.py).
    fn note(&self, what: &str) {
        let Some(dir) = crate::testenv::str_var("OSIS_MEMO_KINDS") else { return };
        let Ok(krate) = std::env::var("CARGO_PKG_NAME") else { return };
        let file = std::fs::OpenOptions::new().create(true).append(true).open(std::path::Path::new(&dir).join(krate));
        let _ = file.and_then(|mut f| std::io::Write::write_all(&mut f, format!("{what}\t{}\t{}\n", self.name, self.at.file()).as_bytes()));
    }
}

/// Whether `sampled` picks this one.
#[cfg(debug_assertions)]
pub(crate) fn picked() -> bool {
    sampled().is_some_and(|n| random().is_multiple_of(n))
}

/// A random number, seeded per thread from the process's random hasher.
#[cfg(debug_assertions)]
fn random() -> u64 {
    MISS_RNG.with(|r| {
        // xorshift64
        let mut x = r.get();
        if x == 0 {
            x = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), 0u8) | 1;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        r.set(x);
        x
    })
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
pub struct Stamps(Arc<Mutex<Table>>, Arc<Owners>);

/// Its container shows what it holds: no stamp, one of a key removed among them, is a value.
impl std::fmt::Debug for Stamps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Stamps")
    }
}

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

    /// The stamps of a container that an undone stretch puts back by value (a persistent container
    /// restored from its clone at the stretch's start, `Core::rollback_to`), writing nothing: the
    /// stretch's end writes each key it moved again (`Undoable`). A container that undoes its
    /// writes by writes of its own stamps those, and is none of these.
    pub fn restored(self) -> Stamps {
        lock(&self.0).restored = true;
        self
    }

    /// The stamps of a container written only by the acts of the verdict table at place
    /// `stratum` of the fixed order (`Verdicts`): a table earlier in the order reading it is a
    /// debug failure, naming the container.
    pub fn stratum(self, stratum: u8) -> Stamps {
        lock(&self.0).stratum = Some(stratum);
        self
    }

    /// Key `h` written or removed (`Table::wrote`), and the removal stamps pruned when due. `key`:
    /// itself, where it came or went, for the log's readers and for what an undo gives them.
    fn write(&self, t: &mut Table, h: u64, present: bool, key: Option<impl FnOnce() -> AnyKey>) {
        let noted = t.restored && in_stretch();
        // (made only while one may take it)
        let key = key.filter(|_| noted || !t.marks.is_empty()).map(|k| k());
        if noted {
            note_undo(&self.0, Undo::Key(h, key.clone()));
        }
        if t.wrote(h, present, key) && PRUNING.get() {
            t.prune();
        }
    }

    /// `write` of a key that no reader of the log is given.
    fn write_hash(&self, t: &mut Table, h: u64, present: bool) {
        self.write(t, h, present, None::<fn() -> AnyKey>);
    }

    /// Key `k` was written (`present`) or removed.
    pub fn wrote<Q: Hash + ?Sized>(&self, k: &Q, present: bool) {
        self.write_hash(&mut lock(&self.0), hash(k), present);
    }

    /// `k`'s stamp key.
    pub fn key<Q: Hash + ?Sized>(k: &Q) -> StampKey {
        StampKey(hash(k))
    }

    /// `wrote` of a key named by its stamp key.
    pub fn wrote_key(&self, k: StampKey, present: bool) {
        self.write_hash(&mut lock(&self.0), k.0, present);
    }

    /// Byte key `k` was written or removed: moves what read it and what read a prefix of it
    /// (`read_prefix`).
    pub fn wrote_bytes(&self, k: &[u8], present: bool) {
        let mut t = lock(&self.0);
        self.write_hash(&mut t, hash(k), present);
        let v = t.ver;
        let under: Vec<u64> = t.prefixes.iter().filter_map(|(n, ps)| k.get(..*n).map(prefix_hash).filter(|h| ps.contains(h))).collect();
        for h in under {
            t.keys.insert(h, v);
            t.log(Logged::Key { h, present: true, added: None });
        }
    }

    /// `wrote(k, present)` by a container that knows whether `k` was absent before (`added`):
    /// a `Feed` on it is given `k`.
    pub fn wrote_added<Q: Hash + Clone + Send + Sync + 'static>(&self, k: &Q, present: bool, added: bool) {
        self.write(&mut lock(&self.0), hash(k), present, (added && present).then_some(|| Arc::new(k.clone()) as AnyKey));
    }

    /// Key `k` removed, kept in the log for a `Removals` reader.
    pub fn wrote_removed<Q: Hash + Clone + Send + Sync + 'static>(&self, k: &Q) {
        self.write(&mut lock(&self.0), hash(k), false, Some(|| Arc::new(k.clone()) as AnyKey));
    }

    /// The stretch open, if any, gives `k` to this container's `Feed`s if it is undone, though
    /// nothing is written now: for what was settled in it by state that goes back (`Verdicts`).
    pub(crate) fn give_if_undone<Q: Hash + Clone + Send + Sync + 'static>(&self, k: &Q) {
        if in_stretch() {
            note_undo(&self.0, Undo::Key(hash(k), Some(Arc::new(k.clone()))));
        }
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
        debug_assert!(!t.restored, "a change naming no key, which no undo would write again");
        t.tick();
        t.log(Logged::Whole);
    }

    /// The container changed in a way no key names.
    pub fn wrote_all(&self) {
        let mut t = lock(&self.0);
        if t.restored && in_stretch() {
            note_undo(&self.0, Undo::All);
        }
        t.wrote_all();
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
                debug_assert!(!t.restored, "a stretch's end writes its keys again, and knows no prefix of them");
                if t.prefixes.entry(p.len()).or_default().insert(h) {
                    let v = t.ver;
                    t.keys.insert(h, v);
                }
            }
            record(&self.0, || Some(h));
        }
    }

    /// The whole container is read.
    pub fn read_all(&self) {
        record(&self.0, || None);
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

/// What the undo of a stretch writes again of a restored table (`Stamps::restored`).
enum Undo {
    /// A key, by hash, and itself where a `Feed` is given it.
    Key(u64, Option<AnyKey>),
    /// Every key.
    All,
}

/// What the stretches open on a thread wrote of restored tables, in order.
#[derive(Default)]
struct Journal {
    open: usize,
    wrote: Vec<(Arc<Mutex<Table>>, Undo)>,
}

thread_local! {
    static JOURNAL: RefCell<Journal> = RefCell::default();
}

/// Whether an `Undoable` stretch is open on this thread.
fn in_stretch() -> bool {
    JOURNAL.with(|j| j.borrow().open > 0)
}

/// The stretch open writes `what` of table `t` again if it is undone.
fn note_undo(t: &Arc<Mutex<Table>>, what: Undo) {
    JOURNAL.with(|j| j.borrow_mut().wrote.push((t.clone(), what)));
}

/// A stretch of writes that may be undone whole (a transaction). **An undone write is a write**:
/// every key the stretch moved is stamped anew once it is put back, by its container's own undo
/// or, for a container put back by value (`Stamps::restored`), by the stretch's end. So no stamp
/// ever comes back: what was made on a write of the stretch holds nowhere after it, whoever made
/// it, and what was made before it on a key it wrote is made again. A computation that writes
/// what it reads and undoes that (a trial) answers right and is not kept.
pub struct Undoable {
    /// The journal's length at its start.
    from: usize,
    /// Whether its end undoes it: one dropped by an unwind does.
    undo: bool,
    /// It ends on the thread it began on, whose journal it is.
    _thread: std::marker::PhantomData<*const ()>,
}

impl Undoable {
    pub fn start() -> Undoable {
        JOURNAL.with(|j| {
            let mut j = j.borrow_mut();
            j.open += 1;
            Undoable { from: j.wrote.len(), undo: true, _thread: std::marker::PhantomData }
        })
    }

    /// The stretch ends, undone (`undo`; its containers are put back already) or kept: what it
    /// wrote is then the stretch's around it.
    pub fn end(mut self, undo: bool) {
        self.undo = undo;
    }
}

impl Drop for Undoable {
    fn drop(&mut self) {
        let undone = JOURNAL.with(|j| {
            let mut j = j.borrow_mut();
            j.open -= 1;
            let from = match (self.undo, j.open) {
                (true, _) => self.from.min(j.wrote.len()),
                (false, 0) => {
                    j.wrote.clear();
                    0
                }
                (false, _) => j.wrote.len(),
            };
            j.wrote.split_off(from)
        });
        let mut again: std::collections::HashSet<(usize, Option<u64>, bool)> = Default::default();
        for (t, what) in undone {
            let p = Arc::as_ptr(&t) as usize;
            match what {
                Undo::Key(h, key) if again.insert((p, Some(h), key.is_some())) => lock(&t).put_back(h, key),
                Undo::All if again.insert((p, None, false)) => lock(&t).wrote_all(),
                _ => {}
            }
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
        t.absent = u64::MAX;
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
    /// The stamp of the process at the publish: what is read here was so then.
    pub fn stamp(&self) -> u64 {
        self.h
    }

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
/// one per read, so it is packed: 32 bytes.
#[derive(Clone, Debug)]
struct Dep {
    table: Arc<Mutex<Table>>,
    /// The key's hash, unless `whole`.
    key: u64,
    seen: u64,
    /// A read of the whole container, not of `key`.
    whole: bool,
}

const _: () = assert!(std::mem::size_of::<Dep>() == 32);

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

/// What a computation read, none of it failing: all that an answer is kept by. `Frame::sound` alone
/// makes one, so nothing made over a failed read can be kept.
struct Reads {
    deps: Vec<Dep>,
    /// The times the answer holds over.
    spans: Vec<Span>,
}

/// What the memo computing on this thread has read so far.
#[derive(Default)]
pub(crate) struct Frame {
    /// A memo or `Effects` computing (`recorded_frame`), not an `Unrecorded` hold.
    computing: bool,
    deps: Vec<Dep>,
    /// Each dep's place in `deps`, by `Dep::id`.
    seen: HashMap<(usize, Option<u64>), usize, Ids>,
    /// The times its answer holds over, one span per clock read (`Clock`).
    spans: Vec<Span>,
    /// A read failed while it was open (`read_failed`): its answer is not kept.
    failed: bool,
}

impl Frame {
    /// What it read, unless a read failed.
    fn sound(self) -> Option<Reads> {
        (!self.failed).then_some(Reads { deps: self.deps, spans: self.spans })
    }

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

/// The process's latest stamp: equal at two times, no container changed between, on any thread.
pub fn latest() -> u64 {
    STAMPS.load(Ordering::Acquire)
}

/// Counts the changes of every container's stamps in the process (a write, a move, a drop a
/// reader holds): equal at two times, no stamped container changed between, so a follower at its
/// fixed point at the first has nothing to do at the second (`Quiet`). Writes on other threads
/// count too: they cost a follow, never a missed change.
pub fn writes() -> u64 {
    WRITES.load(Ordering::Relaxed)
}

/// Whether a skip on `writes` (`Quiet::holds`, `Cutoff`'s due keys) may be taken now. Debug
/// builds: false at random while skips miss (`OSIS_QUIET_MISS=1`), so a test shows any state that depends on whether a skip was taken, which other
/// threads' writes decide (notes/test-harnesses.md, Skips that miss).
pub fn skip_allowed() -> bool {
    #[cfg(debug_assertions)]
    {
        static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *ENV.get_or_init(|| crate::testenv::u64_var("OSIS_QUIET_MISS") == Some(1)) {
            return random().is_multiple_of(2);
        }
    }
    true
}

#[cfg(debug_assertions)]
thread_local! {
    static MISS_RNG: Cell<u64> = const { Cell::new(0) };
}

/// A follower's fixed point (`Engine::follow`'s parts, `Cutoff`): `writes` when one of its
/// follows ended having written nothing. While that stands and the follower has nothing pending
/// (`Effects::idle`), a follow would find nothing due and write nothing: it may return at once.
/// Another thread's writes (another engine's) break it, so whether a follow runs depends on the
/// process.
#[derive(Clone, Copy, Debug, Default)]
pub struct Quiet(Option<u64>);

impl Quiet {
    /// Whether a follow of an `idle` follower has nothing to do.
    pub fn holds(&self, idle: bool) -> bool {
        idle && self.0 == Some(writes()) && skip_allowed()
    }

    /// The follow begun when `writes` was `from` ended, `ok` if it succeeded: a fixed point when
    /// nothing was written since.
    pub fn ended(&mut self, from: u64, ok: bool) {
        self.0 = (ok && writes() == from).then_some(from);
    }
}

thread_local! {
    static FAILED_READS: Cell<u64> = const { Cell::new(0) };
}

/// A read of a container failed on this thread (a store's row or blob). What the code computing
/// made of it is an answer to nothing: no memo keeps it, and a key settled over it stays due.
pub fn read_failed() {
    FAILED_READS.set(FAILED_READS.get() + 1);
}

/// The reads failed on this thread so far (`read_failed`): equal at two times, none did between.
pub fn failed_reads() -> u64 {
    FAILED_READS.get()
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
    /// What `check_effects` last said on this thread.
    static EFFECT_CHECKS: Cell<Option<bool>> = const { Cell::new(None) };
}

/// Tests: from now on `Effects` on this thread give keys to compare (`effects::Checks`), or none. Where it is not called they
/// do but where costs are counted (`costs::take`), as a comparison's settle warms caches and is one more round of its owner's:
/// for a harness that reads a count as a sign, not as work.
pub fn check_effects(on: bool) {
    #[cfg(debug_assertions)]
    EFFECT_CHECKS.set(Some(on));
    #[cfg(not(debug_assertions))]
    let _ = on;
}

/// Whether `Effects` on this thread give keys to compare (`check_effects`; this crate's own tests say what `due` gives to the
/// key, so there only where it is called).
#[cfg(debug_assertions)]
pub(crate) fn effect_checks() -> bool {
    !comparing() && (sampled().is_some() || EFFECT_CHECKS.get().unwrap_or(!cfg!(test) && !crate::costs::on()))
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
/// comparison's, so a memo hit inside it is not compared itself (`Checks::hit`).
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

/// Runs `f` and returns its frame.
pub(crate) fn recorded_frame<T>(f: impl FnOnce() -> T) -> (T, Frame) {
    let _open = Open::start(true);
    let failed = failed_reads();
    let out = f();
    let frame = FRAMES.with(|fr| fr.borrow_mut().pop()).unwrap_or_default();
    (out, Frame { failed: failed_reads() != failed, ..frame })
}

/// What a function run by `recorded` read: for a follower handed the value later (`Effects::put`).
pub struct Recorded(Frame);

impl Recorded {
    /// Whether a read failed in it (`read_failed`).
    pub fn failed(&self) -> bool {
        self.0.failed
    }
}

/// `f`'s value, with what it read.
pub fn recorded<T>(f: impl FnOnce() -> T) -> (T, Recorded) {
    let (out, frame) = recorded_frame(f);
    (out, Recorded(frame))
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
    runs: Box<[Run]>,
    /// The times it holds over: a hit needs this thread's judging time inside.
    spans: Box<[Span]>,
    /// The newest stamp it saw: a read at a view older than it does not take it (`Horizon`).
    newest: u64,
    #[cfg(debug_assertions)]
    checks: Checks,
}

/// The reads `deps[start..end]` of an answer, all of one container, and that container's whole
/// stamp when they last all held (`None`: not looked at yet). While it stands every stamp of the
/// container does (`Table::ver`), so they hold without a key looked up: a hit costs a lock per
/// container read, not a lookup per key, until the container changes.
struct Run {
    start: usize,
    end: usize,
    /// The whole stamp plus one (0: not looked at; a dropped container's wraps to 0, never
    /// taken as held).
    held_at: AtomicU64,
}

impl Clone for Run {
    fn clone(&self) -> Run {
        Run { start: self.start, end: self.end, held_at: AtomicU64::new(self.held_at.load(Ordering::Relaxed)) }
    }
}

impl<V> Entry<V> {
    fn new(value: V, Reads { mut deps, spans }: Reads) -> Entry<V> {
        deps.sort_by_key(|d| Arc::as_ptr(&d.table) as usize);
        let deps: Arc<[Dep]> = deps.into();
        let runs = runs_of(&deps);
        Entry {
            value,
            #[cfg(debug_assertions)]
            checks: Checks::new(&deps, &runs),
            runs,
            newest: deps.iter().map(|d| d.seen).max().unwrap_or(0),
            deps,
            spans: spans.into(),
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
        self.runs.iter().all(|g| {
            let deps = self.deps.get(g.start..g.end).unwrap_or_default();
            let Some(first) = deps.first() else { return true };
            let Some(lazy) = Self::run_stamps_hold(g, deps) else { return false };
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
        self.runs.iter().all(|g| Self::run_stamps_hold(g, self.deps.get(g.start..g.end).unwrap_or_default()).is_some())
    }

    /// Whether the reads `deps` of run `g` have their stamps: then the cutoff whose rows
    /// they are, if any.
    fn run_stamps_hold(g: &Run, deps: &[Dep]) -> Option<Option<Arc<dyn Lazy>>> {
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

/// The runs of `deps` reading one container (`Run`).
fn runs_of(deps: &[Dep]) -> Box<[Run]> {
    let mut out: Vec<Run> = Vec::new();
    for (i, d) in deps.iter().enumerate() {
        match out.last_mut() {
            Some(g) if deps.get(g.start).is_some_and(|x| Arc::ptr_eq(&x.table, &d.table)) => g.end = i + 1,
            _ => out.push(Run { start: i, end: i + 1, held_at: AtomicU64::new(0) }),
        }
    }
    out.into()
}

/// Debug builds: where a kept answer was last known right, kept or compared (`Kind`).
#[cfg(debug_assertions)]
#[derive(Clone, Copy, Debug)]
struct Checks {
    /// `moves` of its reads then.
    at: u128,
    /// The process's latest stamp then.
    seen: u64,
}

#[cfg(debug_assertions)]
impl Checks {
    fn new(deps: &[Dep], runs: &[Run]) -> Checks {
        Checks { at: moves(deps, runs), seen: latest() }
    }

    /// A hit on an answer of `kind` that read `deps`: whether to compare it, and its sort (`Kind::wants`). One inside a
    /// comparison is not: the outer hit is compared.
    fn hit(&mut self, kind: &Kind, deps: &[Dep], runs: &[Run]) -> Option<bool> {
        let seen = latest();
        if seen == self.seen || comparing() || !kind.wants(true) && !kind.wants(false) && sampled().is_none() {
            return None;
        }
        let at = moves(deps, runs);
        let near = at != self.at;
        if !kind.wants(near) && !picked() {
            return None;
        }
        *self = Checks { at, seen };
        Some(near)
    }
}

/// The changes so far of the containers an entry read (`deps` in its `runs`), summed: it moves
/// exactly when one of them changed (each count only grows; a dropped container's goes to
/// `u64::MAX`).
#[cfg(debug_assertions)]
fn moves(deps: &[Dep], runs: &[Run]) -> u128 {
    runs.iter().filter_map(|g| deps.get(g.start)).map(|d| u128::from(lock(&d.table).ver)).sum()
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
    #[cfg(debug_assertions)]
    kind: &'static Kind,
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
/// to compare it with a fresh run (debug builds, `Checks::hit`).
struct Hit<V> {
    value: V,
    deps: Arc<[Dep]>,
    spans: Box<[Span]>,
    check: Option<bool>,
}

/// A memo checks every entry and drops those that no longer hold when it has grown to `SWEEP`
/// times what the last check kept. Performance switch: at 1 every new entry checks them all;
/// at infinity an answer nobody asks for again is never dropped.
const SWEEP: usize = 2;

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
    #[track_caller]
    pub fn new(name: &'static str) -> Self {
        Memo(Arc::new(MemoTables { name, #[cfg(debug_assertions)] kind: Kind::of(name), entries: Mutex::default(), checking: Mutex::default(), slot: Mutex::new(None) }))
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

    /// Debug builds, when `check`: `value` is what `fresh` gives now (a fresh run that fails, or
    /// in which a read did, compares nothing). The run reads unrecorded, uncounted (`costs::paused`) and as a
    /// comparison (`comparing`).
    fn compare<C, E>(ctx: &mut C, memo: &impl Fn(&C) -> &Self, check: Option<bool>, value: &V, fresh: &impl Fn(&mut C) -> Result<V, E>, why: &str) {
        let Some(near) = check else { return };
        let failed = failed_reads();
        if let Ok(fresh) = crate::costs::paused(|| unrecorded(|| comparing_run(|| fresh(ctx))))
            && failed_reads() == failed
        {
            assert!(fresh == *value, "memo {}: kept {value:?}, a fresh run gives {fresh:?} ({why})", memo(ctx).name);
            #[cfg(debug_assertions)]
            memo(ctx).kind.stood(near);
            #[cfg(not(debug_assertions))]
            let _ = near;
        }
    }

    /// `f` run and kept; inside a debug check (`costs::pausing`) kept for checks alone: what a
    /// check computed would spare the measured code a run, so the counts would follow the
    /// check's schedule.
    fn run<C, E>(ctx: &mut C, memo: &impl Fn(&C) -> &Self, k: &K, f: &impl Fn(&mut C) -> Result<V, E>) -> Result<V, E> {
        let _s = crate::costs::span(memo(ctx).name);
        #[cfg(debug_assertions)]
        if !crate::costs::pausing() {
            memo(ctx).kind.ran();
        }
        let (value, frame) = recorded_frame(|| f(ctx));
        // what a failure read is read by whoever asked, too
        depend(&frame.deps, &frame.spans);
        let value = value?;
        if let Some(reads) = frame.sound() {
            memo(ctx).keep(k, &value, reads);
        }
        Ok(value)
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
                let check = e.checks.hit(self.kind, &e.deps, &e.runs);
                #[cfg(not(debug_assertions))]
                let check = None;
                return Some(Hit { value: e.value.clone(), deps: e.deps.clone(), spans: e.spans.clone(), check });
            }
        }
        if let Some(v) = &view {
            let slot = lock(&self.slot);
            if let Some(e) = slot.as_ref().filter(|(id, _)| *id == v.id).and_then(|(_, m)| m.get(k)).filter(|e| spans_hold(&e.spans)) {
                return Some(Hit { value: e.value.clone(), deps: e.deps.clone(), spans: e.spans.clone(), check: None });
            }
        }
        let checking = lock(&self.checking);
        let e = checking.map.get(k).filter(|e| crate::costs::pausing() && e.hits(view.as_deref()))?;
        Some(Hit { value: e.value.clone(), deps: e.deps.clone(), spans: e.spans.clone(), check: None })
    }

    /// Keeps `value` for `k`: in the shared table unless computed at a view over a stamp newer
    /// than the view's (then in the view's slot, valid there alone). A sweep drops entries
    /// whose reads moved, whatever the time: one holding over another interval may serve
    /// another judging time.
    fn keep(&self, k: &K, value: &V, reads: Reads) {
        if let Some(v) = reading().filter(|v| reads.deps.iter().any(|d| d.seen > v.h)) {
            if crate::costs::pausing() {
                return;
            }
            let mut slot = lock(&self.slot);
            if slot.as_ref().is_none_or(|(id, _)| *id < v.id) {
                *slot = Some((v.id, HashMap::new()));
            }
            // a view older than the slot's keeps nothing
            if let Some((_, m)) = slot.as_mut().filter(|(id, _)| *id == v.id) {
                m.insert(k.clone(), Entry::new(value.clone(), reads));
            }
            return;
        }
        let table = if crate::costs::pausing() { &self.checking } else { &self.entries };
        let mut entries = lock(table);
        entries.map.insert(k.clone(), Entry::new(value.clone(), reads));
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
        Memo(Arc::new(MemoTables { name: self.name, #[cfg(debug_assertions)] kind: self.kind, entries: Mutex::new(entries), checking: Mutex::default(), slot: Mutex::new(None) }))
    }
}

/// A map outside the engine's indexes whose reads and writes are stamped (a module's own, as `Followed`).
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
    pub fn new(name: &'static str) -> Self {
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
    /// Removes `k`; a removal of an absent key changes nothing and stamps nothing.
    pub fn remove(&mut self, k: &K) -> Option<V> {
        let v = self.map.remove(k);
        if v.is_some() {
            self.stamps.wrote(k, false);
        }
        v
    }
    /// Sets `k` to what `f` makes of its value, handed over owned (`None`: absent, removed): an
    /// edit in place, stamped as an insert, never a removal and an insert; absent before and after stamps nothing. `f`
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

impl<K: Ord + Hash, V: Ord> Stamped<K, BTreeSet<V>> {
    /// `v` is among those at `k` (`on`), or no more; a key with none is absent. Whether that changed anything.
    pub fn mark(&mut self, k: K, v: V, on: bool) -> bool {
        if self.get(&k).is_some_and(|x| x.contains(&v)) == on {
            return false;
        }
        self.update(k, |x| {
            let mut x = x.unwrap_or_default();
            if on { x.insert(v) } else { x.remove(&v) };
            Some(x).filter(|x| !x.is_empty())
        });
        true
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

/// A map whose owner edits its rows in place, and whose readers rest on a face of each: what `face` gives of a row, and
/// whether there is one. An edit (`get_mut`) stamps its key as it ends, where that moved it, so no change is told by hand
/// and none that moves no face moves a reader. What a row holds beside its face is a stamped container itself, or read by
/// no judgement.
#[derive(Debug)]
pub struct Faced<K, V, F> {
    map: BTreeMap<K, V>,
    face: fn(&V) -> F,
    stamps: Stamps,
}

impl<K: Ord + Clone, V: Clone, F> Clone for Faced<K, V, F> {
    fn clone(&self) -> Self {
        Faced { map: self.map.clone(), face: self.face, stamps: self.stamps.clone() }
    }
}

/// A row of a `Faced` being edited.
pub struct Edit<'a, K: Hash, V, F: PartialEq> {
    key: K,
    row: &'a mut V,
    was: F,
    face: fn(&V) -> F,
    stamps: &'a Stamps,
}

impl<K: Hash, V, F: PartialEq> Deref for Edit<'_, K, V, F> {
    type Target = V;
    fn deref(&self) -> &V {
        self.row
    }
}

impl<K: Hash, V, F: PartialEq> std::ops::DerefMut for Edit<'_, K, V, F> {
    fn deref_mut(&mut self) -> &mut V {
        self.row
    }
}

impl<K: Hash, V, F: PartialEq> Drop for Edit<'_, K, V, F> {
    fn drop(&mut self) {
        if (self.face)(self.row) != self.was {
            self.stamps.wrote(&self.key, true);
        }
    }
}

impl<K: Ord + Hash + Clone, V, F: PartialEq> Faced<K, V, F> {
    /// An empty map whose stamps are named `name`.
    pub fn new(name: &'static str, face: fn(&V) -> F) -> Self {
        Faced { map: BTreeMap::new(), face, stamps: Stamps::named(name) }
    }
    pub fn get(&self, k: &K) -> Option<&V> {
        self.stamps.read(k);
        self.map.get(k)
    }
    pub fn contains_key(&self, k: &K) -> bool {
        self.get(k).is_some()
    }
    /// Each row: a read of them all.
    pub fn iter(&self) -> std::collections::btree_map::Iter<'_, K, V> {
        self.stamps.read_all();
        self.map.iter()
    }
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.iter().map(|x| x.0)
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.iter().map(|x| x.1)
    }
    pub fn get_mut(&mut self, k: &K) -> Option<Edit<'_, K, V, F>> {
        let Faced { map, face, stamps } = self;
        map.get_mut(k).map(|row| Edit { key: k.clone(), was: face(row), row, face: *face, stamps })
    }
    pub fn values_mut(&mut self) -> impl Iterator<Item = Edit<'_, K, V, F>> {
        let Faced { map, face, stamps } = self;
        map.iter_mut().map(|(k, row)| Edit { key: k.clone(), was: face(row), row, face: *face, stamps })
    }
    pub fn insert(&mut self, k: K, v: V) {
        self.stamps.wrote(&k, true);
        self.map.insert(k, v);
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        let v = self.map.remove(k)?;
        self.stamps.wrote(k, false);
        Some(v)
    }
}

/// A time base (the engine's wall time, sync's monotonic clock) whose readers say how long their
/// answer holds. It holds the writer's time, which only the writer sets (`set`); a read judges
/// at a time of its own over it (`judging`), seen by every read of the clock on its thread. A
/// derivation keeps the interval of times its answer holds over (`Span`), and a hit needs the
/// judging time inside it: `reached(t)` holds on its side of `t`; `at` over the times its function
/// gives; one read whole (`now`) at that time alone.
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
    /// The earliest deadline it read: where a follower's wake goes.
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

/// Whether spans `a` and `b` are the same intervals of the same clocks.
fn same_spans(a: &[Span], b: &[Span]) -> bool {
    a.len() == b.len() && a.iter().all(|x| b.iter().any(|y| y.same_clock(x) && (y.from, y.end(), y.whole) == (x.from, x.end(), x.whole)))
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
    /// computing (`computing`), a read of that time alone, as an answer that bounds nothing holds
    /// at no other.
    pub fn now(&self) -> u64 {
        let now = judged(&self.0);
        if computing() {
            record_span(&self.0, now, u64::MAX, true);
        }
        now
    }

    /// `f`'s answer at the time, for a reader whose answer holds over the times `f` gives with it.
    pub fn at<T>(&self, f: impl FnOnce(u64) -> (T, std::ops::Range<u64>)) -> T {
        let now = judged(&self.0);
        let (out, holds) = f(now);
        debug_assert!(holds.contains(&now), "an answer at {now} said to hold over {holds:?}");
        record_span(&self.0, holds.start, holds.end, false);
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

impl<T> StampedSet<T> {
    /// An empty set whose items are stamped with those of every other on `stamps`, so a read of one item in many of them is
    /// one read. Which of them there are its owner has stamped itself: dropped with items in it, one moves nothing.
    pub fn on(stamps: &Stamps) -> Self {
        StampedSet { set: Default::default(), stamps: stamps.clone() }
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
    /// Its items, of which it keeps none.
    pub fn take(&mut self) -> BTreeSet<T> {
        self.set.iter().for_each(|t| self.stamps.wrote_removed(t));
        std::mem::take(&mut self.set)
    }
}

impl<T: Ord + Hash + Clone + Send + Sync + 'static> Extend<T> for StampedSet<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, it: I) {
        it.into_iter().for_each(|t| _ = self.insert(t));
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
        s.wrote_bytes(b"abc", true);
        gate.wait();
        other.join().unwrap();
        assert_eq!(lock(&s.0).keys.len(), 1, "the key's write alone");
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

    // notes/engine.md, Stamps. A row edited in place moves who read it where its face moved, and nobody where the rest of it did.
    #[test]
    fn an_edit_moves_the_readers_of_a_rows_face() {
        let mut m: Faced<u8, (u8, u8), u8> = Faced::new("test faced", |x| x.0);
        (1..3).for_each(|k| m.insert(k, (k, 0)));
        let (one, all): (Memo<u8, Option<u8>>, Memo<(), u8>) = (Memo::new("test one"), Memo::new("test all"));
        let ask = |m: &Faced<u8, (u8, u8), u8>| (one.get(&1, || m.get(&1).map(|x| x.0)), one.get(&2, || m.get(&2).map(|x| x.0)), all.get(&(), || m.values().map(|x| x.0).sum()));
        assert_eq!(ask(&m), (Some(1), Some(2), 3));
        crate::costs::take();
        m.get_mut(&1).unwrap().1 = 5;
        assert_eq!((ask(&m), costs_of(["test one", "test all"])), ((Some(1), Some(2), 3), [0, 0]));
        m.get_mut(&1).unwrap().0 = 7;
        assert_eq!((ask(&m), costs_of(["test one", "test all"])), ((Some(7), Some(2), 9), [1, 1]));
        m.remove(&2);
        assert_eq!((ask(&m), costs_of(["test one", "test all"])), ((Some(7), None, 7), [1, 1]));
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

    // `Undoable`: an undone write is a write. Undone, a stretch moves what read a key it wrote, before it or inside, and
    // nothing else, be it in a step of the stretch that was kept; kept, it moves them as any write does, once.
    #[test]
    fn an_undone_write_is_a_write() {
        let t = Stamps::named("test restored").restored();
        let one: Memo<u8, u8> = Memo::new("test one");
        let whole: Memo<(), u8> = Memo::new("test whole");
        let ask = |k: u8| one.get(&k, || { t.read(&k); k });
        let ask_whole = || whole.get(&(), || { t.read_all(); 0 });
        t.wrote(&1u8, true);
        t.wrote(&3u8, true);
        (1..=4).for_each(|k| assert_eq!(ask(k), k));
        ask_whole();
        crate::costs::take();
        let s = Undoable::start();
        let step = Undoable::start();
        t.wrote(&1u8, true);
        t.wrote(&2u8, true);
        (1..=2).for_each(|k| assert_eq!(ask(k), k));
        step.end(false);
        s.end(true);
        assert_eq!(costs_of(["test one", "test whole"]), [2, 0], "asked inside");
        (1..=4).for_each(|k| assert_eq!(ask(k), k));
        ask_whole();
        assert_eq!(costs_of(["test one", "test whole"]), [2, 1], "what it wrote, no key it did not");
        let s = Undoable::start();
        t.wrote_all();
        ask(3);
        s.end(true);
        ask(3);
        assert_eq!(runs("test one"), 2, "every key");
        let s = Undoable::start();
        t.wrote(&3u8, true);
        ask(3);
        s.end(false);
        ask(3);
        assert_eq!(runs("test one"), 1, "kept");
    }

    // `Undoable`: a prefix first read inside an undone stretch, after a write under it there: what read it moves, and no
    // view from before the writes takes what is read now.
    #[test]
    fn a_prefix_first_read_in_an_undone_stretch_moves_its_readers() {
        let t = Stamps::named("test rows");
        let held = std::cell::Cell::new(0);
        let memo: Memo<u8, u8> = Memo::new("test prefix");
        let ask = || memo.get(&1, || { t.read_prefix(b"ab"); held.get() });
        let old = Horizon::publish(Due::default());
        held.set(1);
        t.wrote_bytes(b"ab1", true);
        let s = Undoable::start();
        held.set(2);
        t.wrote_bytes(b"ab2", true);
        assert_eq!(ask(), 2);
        // the container's undo writes the row again
        t.wrote_bytes(b"ab2", false);
        held.set(1);
        s.end(true);
        assert_eq!(ask(), 1, "what the stretch wrote is undone");
        held.set(0);
        assert_eq!(old.read(ask), 0, "the view stands before the first write");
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

    // A clock read whole holds its reader at that time alone; `reached(t)`, on its side of `t`, a
    // move back past it included. A memo's reads register no wake.
    #[test]
    fn the_clock_moves_readers_whole_or_at_their_horizon() {
        let mut clock = Clock::default();
        clock.set(100);
        let (whole, reached, past): (Memo<(), u64>, Memo<(), bool>, Memo<(), bool>) = (Memo::new("test whole"), Memo::new("test reached"), Memo::new("test past"));
        let ask = |c: &Clock| (whole.get(&(), || c.now()), reached.get(&(), || c.reached(200)), past.get(&(), || c.reached(50)));
        let ran = || costs_of(["test whole", "test reached", "test past"]);
        crate::costs::take();
        assert_eq!(ask(&clock), (100, false, true));
        clock.set(199);
        assert_eq!(ask(&clock), (199, false, true), "before its horizon a reader holds");
        assert_eq!(ran(), [2, 1, 1]);
        clock.set(200);
        assert_eq!(ask(&clock), (200, true, true), "at its horizon it moves");
        assert_eq!(ran(), [1, 1, 0]);
        clock.set(50);
        assert_eq!(ask(&clock), (50, false, true), "a move back moves the readers it leaves out");
        clock.set(49);
        assert_eq!(ask(&clock), (49, false, false));
        assert_eq!(ran(), [2, 1, 1]);
        assert_eq!(clock.next_wake(), None, "memos register no wake");
    }

    // notes/committed-views.md, Time is an input. A read judges at
    // its own time (`judging`) and writes nothing: an answer judged before a `reached` misses
    // after it with no clock write, the writer's time and wakes stay as they were, and one
    // judged at an earlier time than the writer's sees that time.
    #[test]
    fn a_scoped_read_judges_at_its_own_time_and_writes_nothing() {
        let mut clock = Clock::default();
        clock.set(100);
        let until: Memo<(), bool> = Memo::new("test scoped until");
        let ask = |c: &Clock| until.get(&(), || c.reached(200));
        crate::costs::take();
        {
            let _j = clock.judging(150);
            assert!(!ask(&clock));
        }
        {
            let _j = clock.judging(250);
            assert!(ask(&clock), "past its horizon: a miss, though nothing was written");
        }
        assert_eq!(costs_of(["test scoped until"]), [2]);
        assert!(!ask(&clock), "the writer's time, still 100, judges before it");
        assert_eq!((clock.0.now.load(Ordering::Acquire), clock.next_wake()), (100, None), "nothing written");
        let _j = clock.judging(50);
        assert!(!ask(&clock), "an earlier time");
    }

    // `Kind`. Of a kind's kept answers the first asked for after a change is compared, where its own container moved and where
    // another did, then one of each sort for every `PER` runs, whichever key and memo it is; and a read without its stamp is
    // found so.
    #[cfg(debug_assertions)]
    #[test]
    fn a_kind_is_compared_first_and_then_by_its_runs() {
        let (mut m, mut other): (Stamped<u16, u8>, Stamped<u16, u8>) = Default::default();
        let hidden = Cell::new(0u8);
        let kind = Kind::of("test kind");
        let counts = || kind.compared.each_ref().map(|c| c.load(Ordering::Relaxed));
        let ask = |memo: &Memo<u16, u8>, m: &Stamped<u16, u8>, k: u16| memo.get(&k, || m.get(&k).copied().unwrap_or(0) + hidden.get());
        let memo: Memo<u16, u8> = Memo::new("test kind");
        ask(&memo, &m, 1);
        for n in 1..4 {
            m.insert(0, n);
            ask(&memo, &m, 1);
            other.insert(1, n);
            ask(&memo, &m, 1);
            assert_eq!(counts(), [1, 1]);
        }
        (2..2 + PER as u16).for_each(|k| _ = ask(&memo, &m, k));
        let second: Memo<u16, u8> = Memo::new("test kind");
        ask(&second, &m, 1);
        m.insert(0, 4);
        ask(&second, &m, 1);
        other.insert(1, 4);
        ask(&second, &m, 1);
        m.insert(0, 5);
        ask(&memo, &m, 1);
        assert_eq!(counts(), [2, 2]);
        for near in [true, false] {
            let moved = 6 + u8::from(near);
            let memo: Memo<u16, u8> = Memo::new(if near { "test hidden near" } else { "test hidden far" });
            hidden.set(0);
            ask(&memo, &m, 1);
            hidden.set(1);
            if near { m.insert(0, moved) } else { other.insert(1, moved) };
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ask(&memo, &m, 1))).is_err());
        }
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

    // A scan of a prefix moves with a write or removal of any key under it
    // made after the scan, never with one elsewhere; a removal moves what read an absent key of
    // the keys without a stamp.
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
        // or not; removals pruned past the bound move every absent key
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
        for k in 2000..2000 + PRUNE_MIN as u64 {
            stamps.wrote(&k, false);
        }
        assert!(lock(&stamps.0).removed.len() <= PRUNE_MIN, "removal stamps pruned");
        ask(&stamps);
        assert!(runs("test absent") > 0, "a prune moves absent keys");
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
}
