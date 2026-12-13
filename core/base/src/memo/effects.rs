//! Work in proportion to change (notes/engine.md, Derived values): `Effects` follows keys whose
//! values a function derives, and tells which may have moved from the containers' logs of their
//! writes (`Table::log`), never by asking every key; `Feed` is one reader's cursor over the keys
//! a container added.

#[cfg(debug_assertions)]
use super::at_power;
use super::{ClockCell, Dep, Ids, Logged, Span, Table, bucket, copied, judged, lazy_of, lock, recorded_frame, spans_hold};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::marker::PhantomData;
use std::sync::{Arc, Mutex};

/// A settle's report: the value acted on before and the new one, when they differ (`settle`).
pub(super) type Moved<V> = Option<(Option<V>, V)>;

/// What following one key keeps (`Effects::held_reads`).
#[derive(Debug)]
pub struct HeldReads {
    /// The follower's name (`Effects::new`).
    pub follower: &'static str,
    /// The key, as `Debug` prints it.
    pub key: String,
    /// Its value's reads, counted by the container read: its name, else where its stamps were
    /// made; `(whole)`: a read of all of it.
    pub reads: BTreeMap<&'static str, usize>,
}

/// A function's value per followed key, acted on by its owner, with what each last value read.
/// `settle(k, f)` runs `f` recording its reads (a memo's answer read inside counts as what that
/// memo read) and indexes each (container, key) read to `k`; `due()` reads the logs of the
/// containers read since its last call and gives the followed keys whose last value read a stamp
/// written since, or holds over an interval the judging time left (`Clock`). So `due` costs the
/// writes since the last call times their readers here, plus the keys the time moved, never the
/// keys followed; a container nobody follows logs nothing.
pub struct Effects<K, V> {
    name: &'static str,
    /// The followed keys by `seq`, each held here alone.
    followed: HashMap<u64, Followed<K, V>, Ids>,
    /// Want order: `due` gives keys in it, so a run is the same whatever the hashes. A followed
    /// key's `seq` is its name in the index (`Indexed`) and `pending`, which hold no copy of it.
    seq: u64,
    /// The followed keys' `seq`s by the key's hash (`key_hash`): one ordered set, as
    /// `Indexed::keys`.
    seqs: BTreeSet<(u64, u64)>,
    /// Followed keys known due (by `seq`): wanted and not settled since, given by `due` and not
    /// settled since, or moved while their settle read.
    pending: HashSet<u64, Ids>,
    /// What the followed keys' last values read, per container (`Arc::as_ptr` of its table).
    tables: HashMap<usize, Indexed, Ids>,
    /// The followed keys' intervals, per clock read (`Arc::as_ptr` of it).
    clocks: HashMap<usize, Timed, Ids>,
    /// Its place in the fixed order of verdict tables (`in_stratum`, `Verdicts`).
    stratum: Option<u8>,
    #[cfg(debug_assertions)]
    checks: Checks,
}

/// The followed keys (by `seq`) whose last values hold over an interval of one clock, by its
/// ends and starts: a key is due once the judging time is at or past its end, or before its
/// start (settled at a later judging time, or the clock set back). A cutoff row a key read may
/// have narrowed its start in place (`Cutoff::refresh_in`), past the start the key copied, at any
/// time at or before the judging time then: so a judging time before the last one seen (the
/// clock set back), or before a start narrowed to since the last `due` (narrowed while the clock
/// stood ahead, or judged ahead), may be due every key, and each is checked again.
#[derive(Clone)]
struct Timed {
    clock: Arc<ClockCell>,
    ends: BTreeSet<(u64, u64)>,
    starts: BTreeSet<(u64, u64)>,
    /// The judging time at the last `due` or settle.
    seen: u64,
    /// The clock's count of narrowings at the last `due` (`ClockCell::narrowed`).
    narrowed: u64,
}

impl Timed {
    fn new(clock: Arc<ClockCell>) -> Timed {
        let narrowed = lock(&clock.narrowed).0;
        Timed { clock, ends: BTreeSet::new(), starts: BTreeSet::new(), seen: 0, narrowed }
    }

    /// Whether a start a key copied may have been narrowed past judging time `t` since the last
    /// `due`: every key is checked.
    fn back(&self, t: u64) -> bool {
        let n = *lock(&self.clock.narrowed);
        t < self.seen || n.0 != self.narrowed && t < n.1
    }

    /// The keys whose intervals the judging time is out of now, and every key if it went back
    /// (`back`).
    fn left(&self) -> Vec<u64> {
        let t = judged(&self.clock);
        if self.back(t) {
            return self.ends.iter().map(|(_, n)| *n).collect();
        }
        let ended = self.ends.range(..=(t, u64::MAX)).map(|(_, n)| *n);
        let early = self.starts.range((t.saturating_add(1), 0)..).map(|(_, n)| *n);
        ended.chain(early).collect()
    }

    /// Whether some key's interval the judging time is out of, or it went back.
    fn any_left(&self) -> bool {
        let t = judged(&self.clock);
        self.back(t) || self.ends.first().is_some_and(|(e, _)| *e <= t) || self.starts.last().is_some_and(|(s, _)| *s > t)
    }
}

/// Debug builds, on a thread that turned them on (`memo::check_effects`): keys `due` gives
/// though nothing they read moved, after the due ones, so their settle compares the value with
/// the one kept, to find a read the function made without its stamp (a field in no container,
/// the time read unstamped). Two schedules, by powers, as `Memo`'s comparison: a key whose
/// container's log named another key of it, at its 1st, 4th, 16th, ... such `due` (a missed
/// read that moves with a stamped one); every followed key at the 16th, 256th, ... `due` reading a
/// change of a container followed (one that moves alone). Both count what was written, so a
/// follow another thread's write ran, which reads no change, moves neither.
#[cfg(debug_assertions)]
#[derive(Clone, Default)]
struct Checks {
    /// `due` calls that read a change of a container followed (`saw`): a function of what was
    /// written to them, never of how often other threads' writes ran a follow.
    calls: u64,
    /// The `due` running read a change or a stale cutoff row (`find_due`), or found a key due.
    saw: bool,
    /// The keys (by `seq`) the last `due` gave to compare.
    keys: HashSet<u64, Ids>,
    /// The keys (by `seq`) the `due` running found to compare (`find_due`).
    found: Vec<u64>,
}

struct Followed<K, V> {
    key: K,
    seq: u64,
    /// The value last settled (`None`: never since it was wanted).
    value: Option<V>,
    deps: Vec<Dep>,
    /// The times it holds over.
    spans: Box<[Span]>,
    /// Debug builds: `due` calls that found a container it read written, its own reads not
    /// (`Checks`).
    #[cfg(debug_assertions)]
    moved: u64,
}

impl<K, V> Followed<K, V> {
    fn new(key: K, seq: u64, value: Option<V>, deps: Vec<Dep>) -> Self {
        Followed {
            key,
            seq,
            value,
            deps,
            spans: Box::default(),
            #[cfg(debug_assertions)]
            moved: 0,
        }
    }
}

/// The followed keys (by `seq`) that read one container, and this reader's mark in its log.
struct Indexed {
    table: Arc<Mutex<Table>>,
    /// The log is read up to here (`Table::read_log`).
    at: u64,
    /// Keys that read the container whole.
    whole: HashSet<u64, Ids>,
    /// Keys that read each key of it, as (hash read, key), and the hashes read at their
    /// bucket's absent stamp, by bucket: a removal moves those of its bucket. One ordered set,
    /// not a set per hash: most hashes have one reader.
    keys: BTreeSet<(u64, u64)>,
    buckets: HashMap<usize, HashSet<u64, Ids>, Ids>,
    /// Reads indexed here: the mark goes with the last.
    reads: usize,
}

impl Indexed {
    /// The keys that read hash `h`.
    fn readers(&self, h: u64) -> impl Iterator<Item = u64> + '_ {
        self.keys.range((h, 0)..=(h, u64::MAX)).map(|(_, k)| *k)
    }
}

impl Drop for Indexed {
    fn drop(&mut self) {
        lock(&self.table).unmark(self.at);
    }
}

impl<K: Hash + Eq + Clone + std::fmt::Debug, V: Clone + PartialEq + std::fmt::Debug> Effects<K, V> {
    pub fn new(name: &'static str) -> Self {
        Effects {
            name,
            followed: HashMap::default(),
            seq: 0,
            seqs: BTreeSet::new(),
            pending: HashSet::default(),
            tables: HashMap::default(),
            clocks: HashMap::default(),
            stratum: None,
            #[cfg(debug_assertions)]
            checks: Checks::default(),
        }
    }

    /// At place `stratum` of the fixed order of verdict tables (`Verdicts`): a value reading a
    /// container a later table's acts write (`Stamps::stratum`) is a debug failure.
    pub fn in_stratum(mut self, stratum: u8) -> Self {
        self.stratum = Some(stratum);
        self
    }

    /// The earliest time the judging time leaves a followed key's interval, of any clock read:
    /// the key is due then.
    pub fn next(&self) -> Option<u64> {
        self.clocks.values().filter_map(|t| t.ends.iter().next().map(|(e, _)| *e)).filter(|e| *e < u64::MAX).min()
    }

    /// Follows `k`: its next `settle` reports it (nothing was acted on yet). A key followed
    /// already stays as it is.
    pub fn want(&mut self, k: K) {
        if self.seq_of(&k).is_some() {
            return;
        }
        self.seq += 1;
        self.seqs.insert((key_hash(&k), self.seq));
        self.followed.insert(self.seq, Followed::new(k, self.seq, None, Vec::new()));
        self.pending.insert(self.seq);
    }

    /// Stops following `k`: it is never due again until wanted again.
    pub fn unwant(&mut self, k: &K) {
        let Some(n) = self.seq_of(k) else { return };
        if let Some(f) = self.followed.remove(&n) {
            self.unindex(n, &f.deps);
            self.unindex_spans(n, &f.spans);
        }
        self.seqs.remove(&(key_hash(k), n));
        self.pending.remove(&n);
    }

    /// `k`'s `seq`, if followed.
    fn seq_of(&self, k: &K) -> Option<u64> {
        let h = key_hash(k);
        self.seqs.range((h, 0)..=(h, u64::MAX)).map(|(_, n)| *n).find(|n| self.followed.get(n).is_some_and(|f| f.key == *k))
    }

    /// `k`'s record, if followed.
    fn get(&self, k: &K) -> Option<&Followed<K, V>> {
        self.seq_of(k).and_then(|n| self.followed.get(&n))
    }

    fn get_mut(&mut self, k: &K) -> Option<&mut Followed<K, V>> {
        self.seq_of(k).and_then(|n| self.followed.get_mut(&n))
    }

    /// The keys known due (`pending`), as a cutoff's rows hash them (`Lazy`).
    pub(super) fn pending_row_hashes(&self) -> Vec<u64> {
        self.pending.iter().filter_map(|n| self.followed.get(n)).map(|f| super::hash(&f.key)).collect()
    }

    /// The reads the followed keys' last values hold (each a `Dep` and its index entry): what
    /// following costs in memory beside the keys and values.
    pub fn reads_held(&self) -> usize {
        self.followed.values().map(|f| f.deps.len()).sum()
    }

    /// Each followed key's held reads (`reads_held`) by container, in want order: what following
    /// each key keeps, for by-hand probes.
    pub fn held_reads(&self) -> Vec<HeldReads> {
        let mut fs: Vec<&Followed<K, V>> = self.followed.values().collect();
        fs.sort_by_key(|f| f.seq);
        fs.into_iter()
            .map(|f| {
                let mut reads = BTreeMap::new();
                for d in &f.deps {
                    *reads.entry(lock(&d.table).cause(d.whole)).or_default() += 1;
                }
                HeldReads { follower: self.name, key: format!("{:?}", f.key), reads }
            })
            .collect()
    }

    /// Whether no key is known due (wanted and never settled, given by `due` and not settled
    /// since, or moved while its settle read) and the judging time is inside every key's
    /// interval: with nothing written since its last `due`, the next is empty.
    pub fn idle(&self) -> bool {
        self.pending.is_empty() && !self.clocks.values().any(Timed::any_left)
    }

    /// Whether a `due` now may give a key: one is known due, the judging time left a key's
    /// interval, a container a key read changed since this read its log, or a cutoff row a key
    /// read waits for its refresh. Reads no log: O(containers followed). False means the next
    /// `due` gives nothing.
    pub fn may_be_due(&self) -> bool {
        !self.pending.is_empty() || self.clocks.values().any(Timed::any_left) || self.tables.values().any(|ix| lock(&ix.table).seq != ix.at || lazy_of(&ix.table).is_some_and(|l| !l.stale_keys().is_empty()))
    }

    /// `may_be_due` but for cutoff rows waiting for their refresh (made between transactions,
    /// `Cutoff::refresh_in`): whether a write, the judging time or a key known due moved a value.
    pub fn moved(&self) -> bool {
        !self.pending.is_empty() || self.clocks.values().any(Timed::any_left) || self.tables.values().any(|ix| lock(&ix.table).seq != ix.at)
    }

    /// Whether `k` is followed.
    pub fn wants(&self, k: &K) -> bool {
        self.seq_of(k).is_some()
    }

    /// `k`'s value as last settled, when it holds now: followed, settled, nothing it read
    /// written since (each read's stamp checked, no log read) and the judging time inside its
    /// interval. A key known due fails one of these, or holds again (a cutoff row refreshed to
    /// the same value, an undone stretch's stamps put back) and its value with it. `None`:
    /// settle it.
    pub fn current(&self, k: &K) -> Option<V> {
        let f = self.get(k)?;
        if !f.deps.iter().all(Dep::holds) || !spans_hold(&f.spans) {
            return None;
        }
        f.value.clone()
    }

    /// `k`'s value as last settled, whether or not what it read moved since.
    pub fn value(&self, k: &K) -> Option<V> {
        self.get(k).and_then(|f| f.value.clone())
    }

    /// How many keys are followed.
    pub fn len(&self) -> usize {
        self.followed.len()
    }

    /// Whether no key is followed.
    pub fn is_empty(&self) -> bool {
        self.followed.is_empty()
    }

    /// Whether `k` is followed with a value settled (none since a failed settle).
    pub(super) fn settled_value(&self, k: &K) -> bool {
        self.get(k).is_some_and(|f| f.value.is_some())
    }

    /// The followed keys whose last value read a stamp written since or holds over an interval
    /// the judging time left, and those never settled, in want order. A key stays due until it is settled. Debug builds add, after them, keys
    /// whose settle compares with the value kept (`Checks`).
    pub fn due(&mut self) -> Vec<K> {
        let due = self.find_due(true);
        #[allow(unused_mut)]
        let mut out: Vec<K> = due.iter().filter_map(|n| self.followed.get(n)).map(|f| f.key.clone()).collect();
        #[cfg(debug_assertions)]
        if super::effect_checks() {
            let mut check = std::mem::take(&mut self.checks.found);
            // a `due` reading no change (a follow only another thread's writes ran) moves no schedule
            let saw = std::mem::take(&mut self.checks.saw) || !due.is_empty();
            self.checks.calls += u64::from(saw);
            if saw && self.checks.calls > 1 && at_power(self.checks.calls, 4) {
                let given: HashSet<u64, Ids> = due.iter().chain(check.iter()).copied().collect();
                let rest: Vec<u64> = self.followed.values().filter(|f| !given.contains(&f.seq) && !self.pending.contains(&f.seq) && f.value.is_some()).map(|f| f.seq).collect();
                check.extend(rest);
            }
            check.sort_unstable();
            let keys: Vec<K> = check.iter().filter_map(|n| self.followed.get(n)).map(|f| f.key.clone()).collect();
            self.checks.keys = check.into_iter().collect();
            out.extend(keys);
        }
        out
    }

    /// `due` for a cutoff's link (`Lazy`): brings `pending` up to date with the logs, giving
    /// nothing, counting nothing and scheduling no comparison. Stamps alone: what it finds is
    /// shared by readers judging at other times, each of which checks intervals at its own.
    pub(super) fn find_pending(&mut self) {
        self.find_due(false);
    }

    /// The keys now due, by `seq` in want order, put in `pending`; `full`: a `due`, which also
    /// gives the keys whose intervals the judging time left, counts causes and, in debug builds,
    /// leaves in `checks.found` the keys to compare.
    fn find_due(&mut self, full: bool) -> Vec<u64> {
        let given = std::mem::take(&mut self.pending);
        let mut maybe: HashSet<u64, Ids> = HashSet::default();
        if full {
            for t in self.clocks.values_mut() {
                maybe.extend(t.left());
                t.seen = judged(&t.clock);
                t.narrowed = lock(&t.clock.narrowed).0;
            }
        }
        // per container a prune moved buckets of since the marks (and nothing moved whole), the
        // keys written, removed or pruned (by hash)
        let mut pruned: HashMap<usize, HashSet<u64, Ids>, Ids> = HashMap::default();
        for (p, ix) in self.tables.iter_mut() {
            // a cutoff's rows not yet refreshed move their readers as a write would
            if let Some(l) = lazy_of(&ix.table) {
                let stale = l.stale_keys();
                if !stale.is_empty() {
                    maybe.extend(ix.whole.iter().cloned());
                    #[cfg(debug_assertions)]
                    {
                        self.checks.saw |= full;
                    }
                }
                for h in stale {
                    maybe.extend(ix.readers(h));
                }
            }
            let changes = lock(&ix.table).read_log(&mut ix.at);
            if changes.is_empty() {
                continue;
            }
            #[cfg(debug_assertions)]
            {
                self.checks.saw |= full;
            }
            // any change moves what read it whole
            maybe.extend(ix.whole.iter().cloned());
            let mut buckets = HashSet::new();
            for c in &changes {
                match c {
                    Logged::Key { h, .. } => maybe.extend(ix.readers(*h)),
                    Logged::Bucket(h) => {
                        maybe.extend(ix.readers(*h));
                        buckets.insert(bucket(*h));
                    }
                    Logged::Whole => {}
                    Logged::All => maybe.extend(ix.keys.iter().map(|(_, k)| *k)),
                }
            }
            if buckets.is_empty() {
                continue;
            }
            for x in buckets.iter().filter_map(|b| ix.buckets.get(b)).flatten() {
                maybe.extend(ix.readers(*x));
            }
            if !changes.iter().any(|c| matches!(c, Logged::All)) {
                // keys written: a prune (`Logged::Bucket`) writes none, its keys absent before and after
                let named = changes.iter().filter_map(|c| match c {
                    Logged::Key { h, .. } => Some(*h),
                    _ => None,
                });
                pruned.insert(*p, named.collect());
            }
        }
        maybe.retain(|n| !given.contains(n));
        if full {
            crate::costs::count("effects: candidates", (given.len() + maybe.len()) as u64);
        }
        // a logged write of a key read, before the read or by a key sharing its hash, moved
        // nothing: the stamps say which did. A key absent now and written by nothing since moved
        // only with a pruned removal (`Table::prune`), its own or another key's: it was absent at
        // the read too (read present, its removal is a write since), so its value stands, read
        // again at the bucket's stamp now. Not for a key given before: the
        // write that moved it may be in an earlier `due`'s log
        let bucket_only = |d: &Dep| -> bool {
            let Some(h) = d.key() else { return false };
            let Some(named) = pruned.get(&(Arc::as_ptr(&d.table) as usize)) else { return false };
            !named.contains(&h) && !lock(&d.table).keys.contains_key(&h) && !lazy_of(&d.table).is_some_and(|l| l.stale(Some(h)))
        };
        let mut due: Vec<u64> = Vec::new();
        for (n, was_given) in given.iter().map(|n| (*n, true)).chain(maybe.into_iter().map(|n| (n, false))) {
            let Some(f) = self.followed.get_mut(&n) else { continue };
            let (mut moved, mut stale) = (f.value.is_none() || full && !spans_hold(&f.spans), false);
            for d in f.deps.iter() {
                if moved {
                    break;
                }
                if !d.holds() {
                    stale = true;
                    moved = was_given || !bucket_only(d);
                }
            }
            if moved {
                due.push(n);
            } else {
                if stale {
                    for d in f.deps.iter_mut() {
                        d.seen = lock(&d.table).stamp(d.key());
                    }
                }
                #[cfg(debug_assertions)]
                if full && super::effect_checks() {
                    f.moved += 1;
                    if at_power(f.moved, 2) {
                        self.checks.found.push(n);
                    }
                }
            }
        }
        due.sort_unstable();
        if full && crate::costs::on() {
            self.count_causes(&due);
        }
        self.pending.extend(due.iter().copied());
        due
    }

    /// Whether `k`'s settle is a debug comparison (`Checks`): given by the last `due` though
    /// nothing it read moved, and still so. Always false in release builds.
    pub fn checking(&self, k: &K) -> bool {
        #[cfg(debug_assertions)]
        {
            self.get(k).is_some_and(|f| self.checks.keys.contains(&f.seq) && f.value.is_some() && f.deps.iter().all(Dep::holds) && spans_hold(&f.spans))
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = k;
            false
        }
    }

    /// A debug comparison's end (`Checks`): the value settled now must be the one kept, since
    /// nothing it read moved.
    fn compared(&mut self, k: &K, checking: bool, now: &V) {
        if !checking {
            return;
        }
        #[cfg(debug_assertions)]
        {
            if let Some(n) = self.seq_of(k) {
                self.checks.keys.remove(&n);
            }
            let kept = self.get(k).and_then(|f| f.value.as_ref());
            assert!(kept == Some(now), "effects {}: {k:?} kept {kept:?}, a settle with nothing it read written gives {now:?}: it read something unstamped", self.name);
        }
        #[cfg(not(debug_assertions))]
        let _ = (k, now);
    }

    /// `f`'s value for `k`, recorded as `k`'s: `Some((acted, now))` when it differs from the
    /// value last settled (`acted`, `None` for a key wanted since), `None` when it is the same.
    /// `k` is due again once something `f` read is written. A key not followed is not kept: its
    /// value is reported as new.
    pub fn settle(&mut self, k: &K, f: impl FnOnce() -> V) -> Option<(Option<V>, V)> {
        let checking = self.checking(k);
        if !checking && self.holds_again(k) {
            return None;
        }
        let (now, frame) = self.run(checking, f);
        self.compared(k, checking, &now);
        self.record(k, now, frame, checking)
    }

    /// Whether `k`, known due and settled before, holds again: every read of its value has its stamp (a row
    /// given stale by its cutoff refreshed since to the same value, `Lazy`), so it keeps its value
    /// unrun and is due no more. A key given by `due` is settled so with nothing run once what
    /// moved it came back: after one reader's read refreshed a cutoff, its other readers.
    pub(super) fn holds_again(&mut self, k: &K) -> bool {
        let Some(f) = self.get(k) else { return false };
        if !self.pending.contains(&f.seq) || f.value.is_none() || !f.deps.iter().all(Dep::holds) || !spans_hold(&f.spans) {
            return false;
        }
        let n = f.seq;
        self.pending.remove(&n);
        true
    }

    /// `f` run recorded; a debug comparison's run counts no costs.
    fn run<T>(&self, checking: bool, f: impl FnOnce() -> T) -> (T, super::Frame) {
        if checking {
            return crate::costs::paused(|| recorded_frame(f));
        }
        let _s = crate::costs::span(self.name);
        recorded_frame(f)
    }

    /// `settle` with a function that may fail: on `Err` nothing is recorded and `k` stays due,
    /// its value forgotten (the next settle reports it as new), so a failed read is tried again
    /// at the next `due` with no retry kept by the caller.
    pub fn try_settle<E>(&mut self, k: &K, f: impl FnOnce() -> Result<V, E>) -> Result<Option<(Option<V>, V)>, E> {
        let checking = self.checking(k);
        if !checking && self.holds_again(k) {
            return Ok(None);
        }
        let (out, frame) = self.run(checking, f);
        self.settled(k, out, frame)
    }

    /// `try_settle` of a value computed (with what it read, `frame`) while this was not borrowed:
    /// for an owner inside what the function reads (`Cutoff::refresh_in`, which runs a
    /// comparison's function with costs paused, `checking`).
    pub(super) fn settled<E>(&mut self, k: &K, out: Result<V, E>, frame: super::Frame) -> Result<Moved<V>, E> {
        let checking = self.checking(k);
        match out {
            Ok(now) => {
                self.compared(k, checking, &now);
                Ok(self.record(k, now, frame, checking))
            }
            Err(e) => {
                if let Some(old) = self.get_mut(k) {
                    old.value = None;
                    let (n, deps, spans) = (old.seq, std::mem::take(&mut old.deps), std::mem::take(&mut old.spans));
                    self.unindex(n, &deps);
                    self.unindex_spans(n, &spans);
                    self.pending.insert(n);
                }
                Err(e)
            }
        }
    }

    fn record(&mut self, k: &K, now: V, frame: super::Frame, checking: bool) -> Moved<V> {
        #[cfg(debug_assertions)]
        self.check_order(k, &frame.deps);
        if !checking && crate::costs::on() {
            self.count_unchanged(k, &now);
        }
        let Some(old) = self.get_mut(k) else { return Some((None, now)) };
        let n = old.seq;
        let was = old.value.replace(now.clone());
        let spans: Box<[Span]> = frame.spans.into();
        let old_spans = std::mem::replace(&mut old.spans, spans.clone());
        let old_deps = std::mem::replace(&mut old.deps, frame.deps.clone());
        if old_deps.len() == frame.deps.len() && old_deps.iter().zip(&frame.deps).all(|(a, b)| a.id() == b.id()) {
            // the same reads again: the index holds `k` under each already
            self.reindex_buckets(&frame.deps);
        } else {
            // by difference: a run reading most of what the last read (one more thing in a
            // unit) moves the index by what changed (each list holds a read once, `Frame::note`)
            let was: HashSet<(usize, Option<u64>), Ids> = old_deps.iter().map(Dep::id).collect();
            let now: HashSet<(usize, Option<u64>), Ids> = frame.deps.iter().map(Dep::id).collect();
            let gone: Vec<Dep> = old_deps.iter().filter(|d| !now.contains(&d.id())).cloned().collect();
            let (kept, came): (Vec<Dep>, Vec<Dep>) = frame.deps.iter().cloned().partition(|d| was.contains(&d.id()));
            self.unindex(n, &gone);
            self.reindex_buckets(&kept);
            self.index(n, &came);
        }
        self.unindex_spans(n, &old_spans);
        self.index_spans(n, &spans);
        self.pending.remove(&n);
        // a write between a read and its index here is in no log this reader reads
        if !frame.deps.iter().all(Dep::holds) {
            self.pending.insert(n);
        }
        (was.as_ref() != Some(&now)).then_some((was, now))
    }

    /// Debug builds: no read of `k`'s value is of a container a table later in the fixed order
    /// writes (`in_stratum`, `Stamps::stratum`), else which tables run first would decide it.
    #[cfg(debug_assertions)]
    #[allow(clippy::panic)]
    fn check_order(&self, k: &K, deps: &[Dep]) {
        let Some(at) = self.stratum else { return };
        for d in deps {
            let t = lock(&d.table);
            if let Some(s) = t.stratum.filter(|s| *s > at) {
                panic!("verdicts {} (place {at}): {k:?} read {}, written by the table at place {s}", self.name, t.cause(d.whole));
            }
        }
    }

    /// Indexes key `k`'s spans by their ends and starts, and wakes each end's clock then (the
    /// writer acts on the key when the time leaves it).
    fn index_spans(&mut self, k: u64, spans: &[Span]) {
        for s in spans {
            let t = self.clocks.entry(Arc::as_ptr(&s.clock) as usize).or_insert_with(|| Timed::new(s.clock.clone()));
            t.seen = t.seen.max(judged(&s.clock));
            t.ends.insert((s.end(), k));
            if s.from > 0 {
                t.starts.insert((s.from, k));
            }
            if s.to < u64::MAX {
                lock(&s.clock.wakes).insert(s.to);
            }
        }
    }

    fn unindex_spans(&mut self, k: u64, spans: &[Span]) {
        for s in spans {
            let p = Arc::as_ptr(&s.clock) as usize;
            let Some(t) = self.clocks.get_mut(&p) else { continue };
            t.ends.remove(&(s.end(), k));
            t.starts.remove(&(s.from, k));
            if t.ends.is_empty() {
                self.clocks.remove(&p);
            }
        }
    }

    fn index(&mut self, k: u64, deps: &[Dep]) {
        for d in deps {
            let ix = self.tables.entry(Arc::as_ptr(&d.table) as usize).or_insert_with(|| {
                let mut t = lock(&d.table);
                let at = t.seq;
                t.mark(at);
                Indexed { table: d.table.clone(), at, whole: HashSet::default(), keys: BTreeSet::new(), buckets: HashMap::default(), reads: 0 }
            });
            ix.reads += 1;
            match d.key() {
                None => {
                    ix.whole.insert(k);
                }
                Some(h) => {
                    ix.keys.insert((h, k));
                    // only a key read at its bucket's absent stamp moves with another's removal
                    // (one read present has a stamp of its own: its own removal names it); a
                    // change since the read leaves `k` due at once (`settle`)
                    if !lock(&ix.table).keys.contains_key(&h) {
                        ix.buckets.entry(bucket(h)).or_default().insert(h);
                    }
                }
            }
        }
    }

    /// `index` for reads `k` is indexed under already: only a key read at its bucket's absent
    /// stamp now joins its bucket (one present at the earlier read was not in it).
    fn reindex_buckets(&mut self, deps: &[Dep]) {
        for d in deps {
            let Some(h) = d.key() else { continue };
            let Some(ix) = self.tables.get_mut(&(Arc::as_ptr(&d.table) as usize)) else { continue };
            if !lock(&ix.table).keys.contains_key(&h) {
                ix.buckets.entry(bucket(h)).or_default().insert(h);
            }
        }
    }

    fn unindex(&mut self, k: u64, deps: &[Dep]) {
        for d in deps {
            let p = Arc::as_ptr(&d.table) as usize;
            let Some(ix) = self.tables.get_mut(&p) else { continue };
            match d.key() {
                None => {
                    ix.whole.remove(&k);
                }
                Some(h) => {
                    if ix.keys.remove(&(h, k))
                        && ix.readers(h).next().is_none()
                        && let Some(b) = ix.buckets.get_mut(&bucket(h))
                    {
                        b.remove(&h);
                        if b.is_empty() {
                            ix.buckets.remove(&bucket(h));
                        }
                    }
                }
            }
            ix.reads = ix.reads.saturating_sub(1);
            if ix.reads == 0 {
                self.tables.remove(&p);
            }
        }
    }

    /// Counts, per due key, what made it due (`costs::count_by`, under this effects' name): never
    /// settled, or each container whose stamp a read of its last value saw moved.
    fn count_causes(&self, due: &[u64]) {
        for n in due {
            let Some(f) = self.followed.get(n) else { continue };
            if f.value.is_none() {
                crate::costs::count_by(self.name, "unsettled", 1);
                continue;
            }
            let mut moved = false;
            for d in f.deps.iter().filter(|d| !d.holds()) {
                let t = lock(&d.table);
                crate::costs::count_by(self.name, t.cause(d.whole), 1);
                moved = true;
            }
            if !spans_hold(&f.spans) {
                crate::costs::count_by(self.name, "time", 1);
                moved = true;
            }
            if !moved {
                // given by an earlier `due` and not settled since
                crate::costs::count_by(self.name, "given before", 1);
            }
        }
    }

    /// A settle of `k` giving the value it held (a re-run that changed nothing): counted under
    /// `"{name} unchanged"`, and per container whose stamp a read of the last value saw moved
    /// (`"{name} unchanged <- {container}"`; `"nothing moved"` for one given again unmoved).
    fn count_unchanged(&self, k: &K, now: &V) {
        let Some(f) = self.get(k).filter(|f| f.value.as_ref() == Some(now)) else { return };
        let name = unchanged_name(self.name);
        crate::costs::count(name, 1);
        let mut moved = false;
        for d in f.deps.iter().filter(|d| !d.holds()) {
            let t = lock(&d.table);
            crate::costs::count_by(name, t.cause(d.whole), 1);
            moved = true;
        }
        if !spans_hold(&f.spans) {
            crate::costs::count_by(name, "time", 1);
            moved = true;
        }
        if !moved {
            crate::costs::count_by(name, "nothing moved", 1);
        }
    }

    /// Keys followed (tests).
    #[cfg(test)]
    pub(crate) fn marks(&self) -> usize {
        self.tables.len()
    }
}

/// A followed key's name in `Effects::seqs`, keyed per process so a peer choosing keys cannot
/// pick colliding ones.
fn key_hash<K: Hash>(k: &K) -> u64 {
    static KEY: std::sync::OnceLock<std::collections::hash_map::RandomState> = std::sync::OnceLock::new();
    std::hash::BuildHasher::hash_one(KEY.get_or_init(std::collections::hash_map::RandomState::new), k)
}

/// `"{name} unchanged"`, made once per name and thread.
fn unchanged_name(name: &'static str) -> &'static str {
    thread_local! {
        static NAMES: std::cell::RefCell<HashMap<&'static str, &'static str>> = std::cell::RefCell::default();
    }
    NAMES.with(|n| *n.borrow_mut().entry(name).or_insert_with(|| Box::leak(format!("{name} unchanged").into_boxed_str())))
}

/// A table of this reader's, as a clone holds it, marked at `at` for the clone: inside a world
/// copy (`crate::copying`) the copy's table (the original's log, none of its marks: a reader left
/// outside the copy holds none on it), outside one the same table.
fn cloned_table(t: &Arc<Mutex<Table>>, at: u64) -> Arc<Mutex<Table>> {
    let t = if crate::copying::in_copy() { copied(t) } else { t.clone() };
    lock(&t).mark(at);
    t
}

/// A clone follows what the original follows, each value at the reads it was settled at, and
/// reads the logs from where the original stands (inside a world copy, the copy's).
impl<K: Hash + Eq + Clone, V: Clone> Clone for Effects<K, V> {
    fn clone(&self) -> Self {
        let dep = |d: &Dep| Dep { table: if crate::copying::in_copy() { copied(&d.table) } else { d.table.clone() }, ..d.clone() };
        let followed = self.followed.iter().map(|(n, f)| (*n, Followed { key: f.key.clone(), seq: f.seq, value: f.value.clone(), deps: f.deps.iter().map(dep).collect(), spans: f.spans.iter().map(Span::copied).collect(), #[cfg(debug_assertions)] moved: f.moved })).collect();
        let tables = self
            .tables
            .values()
            .map(|ix| {
                let table = cloned_table(&ix.table, ix.at);
                (Arc::as_ptr(&table) as usize, Indexed { table, at: ix.at, whole: ix.whole.clone(), keys: ix.keys.clone(), buckets: ix.buckets.clone(), reads: ix.reads })
            })
            .collect();
        Effects {
            name: self.name,
            followed,
            seq: self.seq,
            seqs: self.seqs.clone(),
            pending: self.pending.clone(),
            tables,
            clocks: self
                .clocks
                .values()
                .map(|t| {
                    let clock = super::copied_clock(&t.clock);
                    (Arc::as_ptr(&clock) as usize, Timed { clock, ..t.clone() })
                })
                .collect(),
            stratum: self.stratum,
            #[cfg(debug_assertions)]
            checks: self.checks.clone(),
        }
    }
}

/// A clone reads on from where the original stands (inside a world copy, the copy's log).
impl<K> Clone for Feed<K> {
    fn clone(&self) -> Self {
        Feed { table: cloned_table(&self.table, self.at), at: self.at, _k: PhantomData }
    }
}

/// One reader's cursor over the keys a container added (`Stamps::wrote_added`) since the
/// reader's mark: nobody drains it and nothing writes it by hand; the container's log keeps
/// what the oldest cursor has not read.
pub struct Feed<K> {
    table: Arc<Mutex<Table>>,
    at: u64,
    _k: PhantomData<fn() -> K>,
}

impl<K: Clone + 'static> Feed<K> {
    pub(super) fn new(table: Arc<Mutex<Table>>) -> Feed<K> {
        let at = {
            let mut t = lock(&table);
            let at = t.seq;
            t.mark(at);
            at
        };
        Feed { table, at, _k: PhantomData }
    }

    /// The keys added since the last call (or the feed's start), in the order added: a key
    /// removed and added again comes again.
    pub fn added(&mut self) -> Vec<K> {
        self.logged(true)
    }

    /// The keys logged with themselves since the last call, written (`present`) or removed.
    fn logged(&mut self, present: bool) -> Vec<K> {
        let changes = lock(&self.table).read_log(&mut self.at);
        changes
            .into_iter()
            .filter_map(|c| match c {
                Logged::Key { present: p, added: Some(k), .. } if p == present => k.downcast_ref::<K>().cloned(),
                _ => None,
            })
            .collect()
    }
}

/// One reader's cursor over the keys a container removed (`Stamps::wrote_removed`) since the
/// reader's mark, as `Feed` is over those added. A rollback restoring a key leaves it given: the
/// reader finds it present.
#[derive(Clone, Debug)]
pub struct Removals<K>(pub(super) Feed<K>);

impl<K: Clone + 'static> Removals<K> {
    /// The keys removed since the last call (or the cursor's start), in the order removed.
    pub fn removed(&mut self) -> Vec<K> {
        self.0.logged(false)
    }
}

impl<K> std::fmt::Debug for Feed<K> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Feed").field("at", &self.at).finish()
    }
}

impl<K> Drop for Feed<K> {
    fn drop(&mut self) {
        lock(&self.table).unmark(self.at);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::super::{Clock, Memo, Stamped, StampedSet, Stamps};
    use super::*;

    /// A key other than 100 whose stamp shares 100's bucket.
    fn bucket_mate() -> u8 {
        let b = bucket(super::super::hash(&100u8));
        (0..=255u8).find(|x| bucket(super::super::hash(x)) == b && *x != 100).unwrap()
    }

    /// `e` following key 1, settled once by `read`.
    fn settle_once<K: From<u8> + Hash + Eq + Clone + std::fmt::Debug, V: Clone + PartialEq + std::fmt::Debug>(e: &mut Effects<K, V>, read: impl FnOnce() -> V) {
        e.want(K::from(1));
        e.due();
        e.settle(&K::from(1), read);
    }

    // notes/engine.md, Derived values. A followed key is due when it was
    // wanted and not settled, or when something its last value read was written since, never
    // otherwise; settle reports a value only when it differs from the one last settled; an
    // unwanted key is never due; a memo read inside a settle counts as what the memo read.
    #[test]
    fn effects_are_due_exactly_when_what_they_read_moved() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut s: StampedSet<u8> = StampedSet::default();
        let memo: Memo<u8, u8> = Memo::new("test inner");
        let mut e: Effects<u8, u8> = Effects::new("test effects");
        let read = |m: &Stamped<u8, u8>, s: &StampedSet<u8>, k: u8| if k == 9 { s.len() as u8 } else { memo.get(&k, || m.get(&k).copied().unwrap_or(0)) };
        e.want(1);
        e.want(2);
        e.want(9);
        assert_eq!(e.due(), [1, 2, 9], "wanted, never settled");
        assert_eq!(e.due(), [1, 2, 9], "due until settled");
        for k in [1, 2, 9] {
            assert_eq!(e.settle(&k, || read(&m, &s, k)), Some((None, 0)));
        }
        assert_eq!(e.due(), Vec::<u8>::new());
        m.insert(3, 3);
        assert_eq!(e.due(), Vec::<u8>::new(), "a key nobody read");
        m.insert(2, 5);
        s.insert(4);
        assert_eq!(e.due(), [2, 9], "a key read through a memo, a container read whole");
        assert_eq!(e.settle(&2, || read(&m, &s, 2)), Some((Some(0), 5)));
        assert_eq!(e.due(), [9], "still due: not settled");
        assert_eq!(e.settle(&9, || read(&m, &s, 9)), Some((Some(0), 1)));
        m.insert(1, 0);
        assert_eq!(e.due(), [1], "written back to the same value: due");
        assert_eq!(e.settle(&1, || read(&m, &s, 1)), None, "settled to the value acted on");
        m.remove(&2);
        assert_eq!(e.due(), [2]);
        e.unwant(&2);
        assert_eq!(e.due(), Vec::<u8>::new(), "unwanted");
        m.insert(2, 7);
        assert_eq!(e.due(), Vec::<u8>::new(), "unwanted, then written");
        e.want(2);
        assert_eq!(e.due(), [2]);
        assert_eq!(e.settle(&2, || read(&m, &s, 2)), Some((None, 7)), "wanted again: reported anew");
        // a read of an absent key moves with its own removal alone, not another's of its bucket
        e.want(100);
        e.settle(&100, || read(&m, &s, 100));
        let removed = bucket_mate();
        m.insert(removed, 1);
        let _ = e.due();
        m.remove(&removed);
        assert_eq!(e.due(), Vec::<u8>::new(), "a removal in the bucket of an absent key read");
        m.insert(100, 1);
        m.remove(&100);
        assert_eq!(e.due(), [100], "the key read came and went");
        e.settle(&100, || read(&m, &s, 100));
        // a write logged before the settle that read it moved nothing since
        m.insert(1, 3);
        assert_eq!(e.settle(&1, || read(&m, &s, 1)), Some((Some(0), 3)));
        assert_eq!(e.due(), Vec::<u8>::new(), "settled after the write");
        // a write after the read, before the settle indexed it, in a container no key read yet
        let mut n: Stamped<u8, u8> = Stamped::default();
        e.settle(&1, || {
            let v = n.get(&1).copied().unwrap_or(0);
            n.insert(1, 4);
            v
        });
        assert_eq!(e.due(), [1], "written during its own settle");
    }

    // `Undoable`. A settle running a stretch it undoes (a trial) moves with
    // what it read, never with the stretch's own undone writes, in an undoable container: a key
    // read before the stretch wrote it, and one read first after the stretch wrote it. In a
    // container not undoable, in a stretch kept, or with a key written between the read and the
    // stretch, it moves as usual; a later write of a key it read moves it.
    #[test]
    fn a_settle_undoing_its_own_writes_moves_only_with_what_it_read() {
        use super::super::Undoable;
        let trial = |t: &Stamps, undone: bool, between: bool| {
            let mut e: Effects<u8, u8> = Effects::new("test trial");
            settle_once(&mut e, || {
                t.read(&1u8);
                if between {
                    t.wrote(&1u8, true);
                }
                let s = Undoable::start();
                t.wrote(&1u8, true);
                t.wrote(&2u8, true);
                t.read(&2u8);
                // the container's undo of its writes
                super::super::undoing(|| {
                    t.wrote(&1u8, false);
                    t.wrote(&2u8, false);
                });
                s.end(undone);
                0
            });
            e
        };
        let undoable = Stamps::named("test undoable").undoable();
        let mut e = trial(&undoable, true, false);
        assert_eq!(e.due(), Vec::<u8>::new(), "undone: its own writes move nothing");
        undoable.wrote(&3u8, true);
        assert_eq!(e.due(), Vec::<u8>::new(), "a key it did not read");
        undoable.wrote(&2u8, true);
        assert_eq!(e.due(), [1], "a key it read, written since");
        assert_eq!(trial(&undoable, false, false).due(), [1], "kept");
        assert_eq!(trial(&undoable, true, true).due(), [1], "written between the read and the stretch");
        assert_eq!(trial(&Stamps::named("test plain"), true, false).due(), [1], "not undoable");
    }

    // `Undoable`. Debug builds: a stretch ended undone that left a write
    // of a container marked undoable without its undo (`undoing`) writing that key again panics
    // naming the container; one whose undo wrote it again, or ended kept, does not.
    #[cfg(debug_assertions)]
    #[test]
    fn an_undone_stretch_leaving_an_undoable_write_panics() {
        use super::super::{undoing, Undoable};
        let run = |undo: &[u8], undone: bool| {
            let t = Stamps::named("test undoable").undoable();
            let s = Undoable::start();
            t.wrote(&1u8, true);
            t.wrote(&2u8, true);
            undoing(|| undo.iter().for_each(|k| t.wrote(k, false)));
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.end(undone))).map_err(|e| e.downcast_ref::<String>().cloned().unwrap_or_default())
        };
        assert!(run(&[2, 1], true).is_ok(), "every write undone");
        assert!(run(&[], false).is_ok(), "kept");
        let e = run(&[2], true).expect_err("key 1 left as written");
        assert!(e.contains("test undoable"), "{e}");
        // a write after the undo is left too
        let t = Stamps::named("test undoable").undoable();
        let s = Undoable::start();
        t.wrote(&1u8, true);
        undoing(|| t.wrote(&1u8, false));
        t.wrote(&1u8, true);
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.end(true))).is_err(), "written again after its undo");
        // a container not marked undoable claims nothing
        let plain = Stamps::named("test plain");
        let s = Undoable::start();
        plain.wrote(&1u8, true);
        s.end(true);
    }

    // `current` is a followed key's value while nothing it read moved:
    // none before its first settle, once a read is written (before any `due`), while `due` gave
    // it and it is not settled since, and once unwanted.
    #[test]
    fn current_is_the_value_while_nothing_it_read_moved() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test current");
        e.want(1);
        assert_eq!(e.current(&1), None, "never settled");
        e.settle(&1, || m.get(&1).copied().unwrap_or(0));
        assert_eq!(e.current(&1), Some(0));
        m.insert(2, 2);
        assert_eq!(e.current(&1), Some(0), "a key it did not read");
        m.insert(1, 5);
        assert_eq!(e.current(&1), None, "written, no due read yet");
        assert_eq!(e.due(), [1]);
        m.insert(1, 0);
        assert_eq!(e.current(&1), None, "given by due, not settled since");
        e.settle(&1, || m.get(&1).copied().unwrap_or(0));
        assert_eq!(e.current(&1), Some(0));
        e.unwant(&1);
        assert_eq!(e.current(&1), None, "unwanted");
    }

    // A settle that reads the same keys again keeps its index, yet a key
    // read present before and absent now moves with its own changes alone; a key present with no
    // stamp of its own (since `wrote_all`) moves with its removal; a write reverted before `due`
    // still makes its reader due.
    #[test]
    fn a_key_read_again_absent_moves_with_its_own_changes() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test again");
        let read = |m: &Stamped<u8, u8>| m.get(&100).copied().unwrap_or(0);
        m.insert(100, 1);
        settle_once(&mut e, || read(&m));
        m.insert(100, 2);
        m.insert(100, 1);
        assert_eq!(e.due(), [1], "written and written back");
        assert_eq!(e.settle(&1, || read(&m)), None);
        m.remove(&100);
        assert_eq!(e.due(), [1]);
        e.settle(&1, || read(&m));
        let other = bucket_mate();
        m.insert(other, 1);
        m.remove(&other);
        assert_eq!(e.due(), Vec::<u8>::new(), "another key of its bucket came and went");
        m.insert(100, 1);
        m.stamps.wrote_all();
        assert_eq!(e.due(), [1], "everything moved");
        e.settle(&1, || read(&m));
        m.remove(&100);
        assert_eq!(e.due(), [1], "the key read present with no stamp of its own removed");
    }

    // Removal stamps stay as many as the keys stamped otherwise (at least
    // the buckets): past that they are pruned, which moves each pruned key's bucket. A reader of
    // an absent key nothing wrote since moves not (its value stands), its own removal pruned
    // included; one of a key present with no
    // stamp of its own (since `wrote_all`) that was written, removed and pruned moves, at the
    // `due` after and at each later one until settled, whatever prunes came between.
    #[test]
    fn a_prune_moves_the_readers_of_what_it_pruned_alone() {
        let ab = super::super::ABSENT_BUCKETS as u16;
        // removes keys `from..` until a prune, stamps bounded throughout
        let churn = |m: &mut Stamped<u16, u8>, from: u16| {
            let was = lock(&m.stamps.0).absent;
            for k in from..from + 4 * ab {
                m.insert(k, 1);
                m.remove(&k);
                assert!(lock(&m.stamps.0).removed.len() <= ab as usize, "removal stamps bounded");
            }
            assert_ne!(lock(&m.stamps.0).absent, was, "a prune moved buckets");
        };
        let mut m: Stamped<u16, u8> = Stamped::default();
        let mut e: Effects<u16, u8> = Effects::new("test pruned");
        settle_once(&mut e, || m.get(&5000).copied().unwrap_or(0));
        let was = m.stamps.stamp(&5000u16);
        for i in 0..4 {
            churn(&mut m, 1000 * i);
            assert_eq!(e.due(), Vec::<u16>::new(), "nothing wrote the absent key read");
        }
        assert_ne!(m.stamps.stamp(&5000u16), was, "its bucket moved");
        m.insert(5000, 1);
        assert_eq!(e.due(), [1], "read again at its bucket's stamp: its own write moves it");
        let mut m: Stamped<u16, u8> = Stamped::default();
        let mut e: Effects<u16, u8> = Effects::new("test pruned own");
        m.insert(9, 1);
        m.remove(&9);
        settle_once(&mut e, || m.get(&9).copied().unwrap_or(0));
        churn(&mut m, 1000);
        assert!(!lock(&m.stamps.0).keys.contains_key(&super::super::hash(&9u16)), "its removal pruned");
        assert_eq!(e.due(), Vec::<u16>::new(), "read absent at its removal, which a prune dropped");
        m.insert(9, 1);
        assert_eq!(e.due(), [1], "its own write moves it");
        let mut m: Stamped<u16, u8> = Stamped::default();
        let mut e: Effects<u16, u8> = Effects::new("test pruned present");
        m.insert(7, 1);
        m.stamps.wrote_all();
        settle_once(&mut e, || m.get(&7).copied().unwrap_or(0));
        m.insert(7, 2);
        m.remove(&7);
        churn(&mut m, 1000);
        assert!(!lock(&m.stamps.0).keys.contains_key(&super::super::hash(&7u16)), "its removal pruned");
        assert_eq!(e.due(), [1], "written, removed and pruned");
        churn(&mut m, 2000);
        assert_eq!(e.due(), [1], "given before, not settled since");
    }

    // A prune hides no write beside it: in the window of a prune that
    // moved the bucket of what a reader read, a write under a prefix it scanned, of an absent
    // key it read (in this container or another), or of one written, removed and pruned there,
    // moves it; one given by a write and pruned before its settle stays due until settled.
    #[test]
    fn a_prune_hides_no_write_beside_it() {
        let ab = super::super::ABSENT_BUCKETS as u16;
        let churn = |m: &mut Stamped<u16, u8>, from: u16| {
            let was = lock(&m.stamps.0).absent;
            for k in from..from + 4 * ab {
                m.insert(k, 1);
                m.remove(&k);
            }
            assert_ne!(lock(&m.stamps.0).absent, was, "a prune moved buckets");
        };
        // a prefix scanned, nothing under it
        let s = Stamps::default();
        let mut e: Effects<u16, u8> = Effects::new("test pruned prefix");
        settle_once(&mut e, || {
            s.read_prefix(b"p");
            0
        });
        let churn_bytes = |s: &Stamps, tag: u8| {
            let was = lock(&s.0).absent;
            for i in 0..4 * ab {
                let k = [b'q', tag, (i >> 8) as u8, i as u8];
                s.wrote_bytes(&k, true);
                s.wrote_bytes(&k, false);
            }
            assert_ne!(lock(&s.0).absent, was, "a prune moved buckets");
        };
        churn_bytes(&s, 0);
        assert_eq!(e.due(), Vec::<u16>::new(), "nothing written under the prefix");
        churn_bytes(&s, 1);
        s.wrote_bytes(b"p1", true);
        churn_bytes(&s, 2);
        assert_eq!(e.due(), [1], "a write under the prefix among prunes");
        // absent keys read, one of them written among prunes, here or in another container
        let read = |m: &Stamped<u16, u8>, n: &Stamped<u16, u8>| m.get(&5000).copied().unwrap_or(0) + m.get(&6000).copied().unwrap_or(0) + n.get(&5000).copied().unwrap_or(0);
        let mut m: Stamped<u16, u8> = Stamped::default();
        let mut n: Stamped<u16, u8> = Stamped::default();
        let mut e: Effects<u16, u8> = Effects::new("test pruned beside");
        settle_once(&mut e, || read(&m, &n));
        churn(&mut m, 0);
        m.insert(6000, 1);
        churn(&mut m, 1000);
        assert_eq!(e.due(), [1], "another absent key read, written among prunes");
        assert_eq!(e.settle(&1, || read(&m, &n)), Some((Some(0), 1)));
        churn(&mut m, 2000);
        n.insert(5000, 1);
        assert_eq!(e.due(), [1], "an absent key of another container written beside a prune");
        assert_eq!(e.settle(&1, || read(&m, &n)), Some((Some(1), 2)));
        m.insert(5000, 1);
        m.remove(&5000);
        churn(&mut m, 3000);
        assert!(!lock(&m.stamps.0).keys.contains_key(&super::super::hash(&5000u16)), "its removal pruned");
        assert_eq!(e.due(), [1], "written, removed and pruned in one window");
        assert_eq!(e.settle(&1, || read(&m, &n)), None);
        // given by a write, then pruned before its settle
        m.insert(5000, 3);
        assert_eq!(e.due(), [1]);
        m.remove(&5000);
        churn(&mut m, 4000);
        assert_eq!(e.due(), [1], "given before, removed and pruned since");
        assert_eq!(e.settle(&1, || read(&m, &n)), None);
        churn(&mut m, 7000);
        assert_eq!(e.due(), Vec::<u16>::new(), "settled: prunes alone move it not");
    }

    // Nothing reacts to what did not change: a reader of an absent key is
    // not moved by removing another absent key of its bucket, by `update` adding a key there and
    // editing it in place, nor by that key's removal.
    #[test]
    fn an_absent_key_moves_only_with_its_own_changes() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test absent");
        let read = |m: &Stamped<u8, u8>| m.get(&100).copied().unwrap_or(0);
        settle_once(&mut e, || read(&m));
        let other = bucket_mate();
        assert_eq!(m.remove(&other), None);
        m.update(other, |v| Some(v.unwrap_or(0) + 1));
        m.update(other, |v| Some(v.unwrap_or(0) + 1));
        m.update(other, |v| v);
        assert_eq!(m.get(&other), Some(&2));
        assert_eq!(e.due(), Vec::<u8>::new(), "nothing of its bucket changed");
        m.update(other, |_| None);
        assert_eq!(e.due(), Vec::<u8>::new(), "another key of its bucket removed");
    }

    // A settle that fails records nothing: the key stays due, its next
    // settle reports it anew, and nothing it read before keeps it.
    #[test]
    fn a_failed_settle_stays_due() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test try");
        e.want(1);
        assert_eq!(e.try_settle(&1, || Ok::<_, ()>(m.get(&1).copied().unwrap_or(0))), Ok(Some((None, 0))));
        m.insert(1, 2);
        assert_eq!(e.due(), [1]);
        assert_eq!(e.try_settle(&1, || m.get(&1).map_or(Err("failed"), |_| Err("failed"))), Err("failed"));
        assert_eq!(e.current(&1), None, "no value holds after a failure");
        assert_eq!(e.due(), [1], "due again after a failure");
        assert_eq!(e.try_settle(&1, || Ok::<_, ()>(m.get(&1).copied().unwrap_or(0))), Ok(Some((None, 2))), "reported anew");
        assert_eq!(e.due(), Vec::<u8>::new());
    }

    // Wanting a key followed already changes nothing: it is not due, and
    // its next settle compares with the value kept.
    #[test]
    fn a_key_wanted_again_stays_as_it_is() {
        let m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test again");
        settle_once(&mut e, || m.get(&1).copied().unwrap_or(0));
        e.want(1);
        assert_eq!(e.due(), Vec::<u8>::new());
        assert_eq!(e.settle(&1, || 0), None, "the same value");
    }

    // The log is kept from the oldest live mark: a reader that reads
    // seldom still sees every write since its last read while another reads often, and a
    // container nobody follows (every reader gone) logs nothing.
    #[test]
    fn a_log_is_kept_for_its_oldest_reader() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let (mut often, mut seldom): (Effects<u8, u8>, Effects<u8, u8>) = (Effects::new("test often"), Effects::new("test seldom"));
        for e in [&mut often, &mut seldom] {
            settle_once(e, || m.get(&1).copied().unwrap_or(0));
        }
        m.insert(1, 1);
        for x in 2..20 {
            m.insert(x, x);
            assert_eq!(often.due(), if x == 2 { vec![1] } else { vec![] });
            often.settle(&1, || m.get(&1).copied().unwrap_or(0));
        }
        assert_eq!(seldom.due(), [1], "the write before the other reader's reads");
        seldom.settle(&1, || m.get(&1).copied().unwrap_or(0));
        assert_eq!(lock(&m.stamps.0).log.len(), 0, "both read it all");
        drop(often);
        seldom.unwant(&1);
        assert!(lock(&m.stamps.0).marks.is_empty());
        m.insert(1, 9);
        assert_eq!(lock(&m.stamps.0).log.len(), 0, "nobody follows it");
        assert_eq!(seldom.marks(), 0);
    }

    // A feed gives the keys added since its last read, in order, each
    // once per addition; a feed started later sees only what came after it; a write of a key
    // present or a removal adds nothing.
    #[test]
    fn a_feed_gives_each_key_added_since_its_mark() {
        let s = Stamps::default();
        let add = |k: u32| s.wrote_added(&k, true, true);
        let mut a: Feed<u32> = s.feed();
        add(1);
        add(2);
        s.wrote_added(&2u32, true, false);
        s.wrote_added(&1u32, false, false);
        let mut b: Feed<u32> = s.feed();
        add(1);
        assert_eq!(a.added(), [1, 2, 1]);
        assert_eq!(a.added(), Vec::<u32>::new());
        add(3);
        assert_eq!(b.added(), [1, 3]);
        assert_eq!(a.added(), [3]);
        drop((a, b));
        add(4);
        assert!(lock(&s.0).log.is_empty() && lock(&s.0).marks.is_empty());
    }

    // `due` costs the writes since its last call times their readers,
    // never the keys followed: a write, a removal of a key read, a removal of a key no one read
    // and a write of a key read whole make the same candidates at n and 10n keys followed.
    #[test]
    fn due_costs_the_writes_not_the_keys_followed() {
        let candidates = |n: u32| {
            let mut m: Stamped<u32, u32> = Stamped::default();
            let mut s: StampedSet<u32> = StampedSet::default();
            (0..n).for_each(|k| { m.insert(k, k); });
            let mut e: Effects<u32, u32> = Effects::new("test cost");
            // every key read present, and one absent key; one reader of `s` whole
            for k in (0..n).chain([n + 1, u32::MAX]) {
                e.want(k);
            }
            e.due();
            for k in (0..n).chain([n + 1]) {
                e.settle(&k, || m.get(&k).copied().unwrap_or(0));
            }
            e.settle(&u32::MAX, || s.len() as u32);
            fn step(e: &mut Effects<u32, u32>, m: &Stamped<u32, u32>, s: &StampedSet<u32>, due: Vec<u32>) -> u64 {
                crate::costs::take();
                let d = e.due();
                assert_eq!(d, due);
                let n = crate::costs::take().iter().filter(|x| x.0 == "effects: candidates").map(|x| x.2).sum::<u64>();
                for k in d {
                    e.settle(&k, || if k == u32::MAX { s.len() as u32 } else { m.get(&k).copied().unwrap_or(0) });
                }
                n
            }
            let mut out = Vec::new();
            m.insert(1, 7);
            out.push(step(&mut e, &m, &s, vec![1]));
            m.remove(&2);
            out.push(step(&mut e, &m, &s, vec![2]));
            m.insert(n + 2, 0);
            m.remove(&(n + 2));
            out.push(step(&mut e, &m, &s, vec![]));
            s.insert(1);
            out.push(step(&mut e, &m, &s, vec![u32::MAX]));
            out
        };
        let few = candidates(200);
        assert_eq!(few, candidates(2000), "candidates per step");
        assert!(few.iter().all(|c| *c <= 2), "{few:?}");
    }

    // A world copied without one of its readers holds no mark of that
    // reader: its log stays empty, while a reader copied with it reads on in the copy.
    #[test]
    fn a_copy_holds_only_its_own_readers_marks() {
        let m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test copy");
        settle_once(&mut e, || m.get(&1).copied().unwrap_or(0));
        let mut alone = crate::copying::copying(|| m.clone());
        alone.insert(1, 1);
        assert!(lock(&alone.stamps.0).log.is_empty() && lock(&alone.stamps.0).marks.is_empty(), "the reader was not copied");
        let (mut both, mut ec) = crate::copying::copying(|| (m.clone(), e.clone()));
        both.insert(1, 2);
        assert_eq!(ec.due(), [1]);
        assert_eq!(e.due(), Vec::<u8>::new(), "the original's world did not move");
        drop(ec);
        assert!(lock(&both.stamps.0).marks.is_empty());
    }

    // A clone follows on from where the original stands, apart from it:
    // each sees the writes after the clone, and dropping one keeps the other's log.
    #[test]
    fn a_clone_follows_on_its_own() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test cloned");
        settle_once(&mut e, || m.get(&1).copied().unwrap_or(0));
        let f = m.stamps.feed::<u8>();
        let mut c = e.clone();
        let mut g = f.clone();
        m.insert(1, 1);
        m.stamps.wrote_added(&7u8, true, true);
        drop(e);
        drop(f);
        assert_eq!(c.due(), [1]);
        assert_eq!(g.added(), [7]);
    }

    // notes/committed-views.md, Time is an input. A settled key's
    // interval end ahead is a wake of its clock, and the key is due when the writer's time
    // reaches it, not before, idle no longer once it has; a clock set back makes due a key judged
    // later, as does a key settled at a later scoped time at an earlier one. A time read whole
    // is due at any move, with no wake.
    #[test]
    fn a_key_is_due_when_the_time_leaves_its_interval() {
        let mut c = Clock::default();
        c.set(10);
        assert_eq!(c.next_wake(), None);
        let mut e: Effects<u8, bool> = Effects::new("test timed");
        settle_once(&mut e, || c.until(Some(30)) >= 30);
        assert_eq!(c.next_wake(), Some(30), "its interval's end, ahead");
        c.set(29);
        assert!(e.idle());
        assert_eq!(e.due(), Vec::<u8>::new());
        c.set(30);
        assert!(!e.idle(), "its end passed: work owed with nothing written");
        assert_eq!(e.due(), [1], "its horizon reached");
        assert_eq!(e.settle(&1, || c.until(None) >= 30), Some((Some(false), true)));
        assert_eq!(c.next_wake(), None);
        c.set(60);
        assert_eq!(e.due(), Vec::<u8>::new());
        c.set(20);
        assert_eq!(e.due(), [1], "the clock went back before its start");
        e.settle(&1, || c.until(Some(50)) >= 50);
        let mut l: Effects<u8, u64> = Effects::new("test later");
        {
            let _j = c.judging(45);
            assert_eq!(e.due(), Vec::<u8>::new());
            settle_once(&mut l, || c.until(None));
        }
        assert_eq!(l.due(), [1], "settled at a later time: due at the writer's");
        let mut w: Effects<u8, u64> = Effects::new("test whole");
        settle_once(&mut w, || c.now());
        assert_eq!(c.next_wake(), Some(50), "a time read whole wakes nothing");
        c.set(21);
        assert_eq!(w.due(), [1], "yet any move makes it due");
        let mut other = Clock::default();
        other.set(10);
        let mut two: Effects<u8, bool> = Effects::new("test two clocks");
        two.want(1);
        two.want(2);
        two.due();
        two.settle(&1, || c.until(Some(70)) >= 70);
        two.settle(&2, || other.until(Some(40)) >= 40);
        assert_eq!(two.next(), Some(40), "the earliest end of its keys, of any clock");
    }

    // `Stamps::restored`: a container put back by value writes nothing at the undo of a
    // stretch, which logs again each key the stretch moved, so a follower that settled inside the
    // stretch on its write settles again.
    #[test]
    fn a_restored_containers_undo_gives_its_followers_the_keys_it_moved() {
        use super::super::Undoable;
        let t = Stamps::named("test restored").restored();
        let mut e: Effects<u8, u8> = Effects::new("test follower");
        e.want(1);
        e.due();
        e.settle(&1, || {
            t.read(&1u8);
            0
        });
        let s = Undoable::start();
        t.wrote(&1u8, true);
        assert_eq!(e.due(), [1]);
        e.settle(&1, || {
            t.read(&1u8);
            1
        });
        s.end(true);
        assert_eq!(e.due(), [1], "the undo put the key back");
        e.settle(&1, || {
            t.read(&1u8);
            0
        });
        // a key read absent inside the stretch, after the stretch's removal of it
        e.want(7);
        e.due();
        let s = Undoable::start();
        t.wrote(&7u8, false);
        e.settle(&7, || {
            t.read(&7u8);
            7
        });
        s.end(true);
        assert_eq!(e.due(), [7], "the undo put its bucket back");
        e.settle(&7, || {
            t.read(&7u8);
            7
        });
        // one read absent after a prune inside the stretch moved its bucket
        e.want(9);
        e.due();
        let s = Undoable::start();
        for k in 100u16..300 {
            t.wrote(&k, false);
        }
        e.settle(&9, || {
            t.read(&9u8);
            9
        });
        s.end(true);
        assert_eq!(e.due(), [9], "the undo put the pruned buckets back");
    }

    // `may_be_due` and `moved` say whether a `due` may give a key: a key wanted and never
    // settled, a container a key read written, the judging time out of a key's interval.
    #[test]
    fn moved_says_what_a_due_may_give() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut c = Clock::default();
        c.set(10);
        let mut e: Effects<u8, u8> = Effects::new("test moved");
        assert!(!e.moved() && !e.may_be_due());
        e.want(1);
        assert!(e.moved() && e.may_be_due(), "wanted, never settled");
        e.due();
        e.settle(&1, || m.get(&1).copied().unwrap_or(0) + u8::from(c.until(Some(20)) >= 20));
        assert!(!e.moved() && !e.may_be_due());
        m.insert(1, 1);
        assert!(e.moved() && e.may_be_due(), "a read written");
        e.due();
        e.settle(&1, || m.get(&1).copied().unwrap_or(0) + u8::from(c.until(Some(20)) >= 20));
        assert!(!e.moved());
        c.set(20);
        assert!(e.moved() && e.may_be_due(), "out of its interval");
    }

    // The time a judgement reads (`Clock::now`) holds only as far as the
    // judgement bounded it: unbounded (outside every `at` and `bound`), any move of the clock
    // moves it; inside an `at` or while a `bound` lives, only reaching that deadline does.
    #[test]
    fn a_time_read_unbounded_moves_with_the_clock() {
        let mut c = Clock::default();
        c.set(10);
        let mut e: Effects<u8, u64> = Effects::new("test time");
        let read = |c: &Clock, k: u8| match k {
            1 => c.now() / 100,
            2 => c.at(|now| (now / 100, Some(100))),
            3 => {
                let _b = c.bound(|_| Some(100));
                c.now() / 100
            }
            _ => c.at(|now| (now / 100, Some(100))) + c.now() / 100,
        };
        for k in 1..=4 {
            e.want(k);
        }
        for k in e.due() {
            e.settle(&k, || read(&c, k));
        }
        c.set(11);
        assert_eq!(e.due(), [1, 4], "unbounded: every move; bounded: not before 100");
        for k in [1, 4] {
            e.settle(&k, || read(&c, k));
        }
        c.set(100);
        assert_eq!(e.due(), [1, 2, 3, 4]);
    }

    // notes/engine.md, Derived values. An unwanted key leaves no reader
    // behind: keys followed after it are due with their own reads alone, a key sharing a read
    // with it still moves with that read, and the key wanted again moves only with what it reads
    // again; a clone's unwant and want leave the original's index as it was.
    #[test]
    fn a_key_followed_after_an_unwanted_one_moves_only_with_its_own_reads() {
        let mut m: Stamped<u8, u8> = Stamped::default();
        let mut s: StampedSet<u8> = StampedSet::default();
        let mut e: Effects<u8, u8> = Effects::new("test effects");
        // key 9 reads `s` whole; key 11 reads what key 1 does; key 1, wanted again, reads 4
        let again = std::cell::Cell::new(false);
        let read = |m: &Stamped<u8, u8>, s: &StampedSet<u8>, k: u8| match k {
            9 => s.len() as u8,
            1 if again.get() => m.get(&4).copied().unwrap_or(0),
            _ => m.get(&(k % 10)).copied().unwrap_or(0),
        };
        let settle = |e: &mut Effects<u8, u8>, m: &Stamped<u8, u8>, s: &StampedSet<u8>| {
            for k in e.due() {
                e.settle(&k, || read(m, s, k));
            }
        };
        for k in [1, 9, 11] {
            e.want(k);
        }
        settle(&mut e, &m, &s);
        e.unwant(&1);
        e.unwant(&9);
        e.want(2);
        e.want(3);
        settle(&mut e, &m, &s);
        s.insert(1);
        assert!(e.due().is_empty(), "the whole reader unwanted");
        m.insert(1, 1);
        assert_eq!(e.due(), [11], "a reader of the same key stays");
        settle(&mut e, &m, &s);
        m.insert(2, 1);
        assert_eq!(e.due(), [2]);
        m.insert(3, 1);
        assert_eq!(e.due(), [2, 3]);
        settle(&mut e, &m, &s);
        again.set(true);
        e.want(1);
        assert_eq!(e.due(), [1], "wanted again: unsettled");
        settle(&mut e, &m, &s);
        m.insert(1, 2);
        assert_eq!(e.due(), [11], "key 1 reads 4 now");
        settle(&mut e, &m, &s);
        m.insert(4, 1);
        assert_eq!(e.due(), [1]);
        settle(&mut e, &m, &s);
        let mut c = e.clone();
        c.unwant(&2);
        c.want(5);
        settle(&mut c, &m, &s);
        m.insert(2, 2);
        m.insert(5, 1);
        assert_eq!((e.due(), c.due()), (vec![2], vec![5]), "each moves with its own keys");
    }

    // notes/engine.md, Derived values. Debug builds with the comparison
    // on (`check_effects`): a settled value that read something unstamped (a plain cell) fails
    // at a comparison once that moved alone (a key no follower read written beside it), never
    // while it holds.
    #[cfg(debug_assertions)]
    #[test]
    fn a_read_without_its_stamp_fails_the_comparison() {
        super::super::check_effects(true);
        let m: std::cell::RefCell<Stamped<u8, u8>> = Default::default();
        let plain = std::cell::Cell::new(1u8);
        let mut e: Effects<u8, u8> = Effects::new("test effects");
        e.want(1);
        e.want(2);
        let read = |k: u8| m.borrow().get(&k).copied().unwrap_or(0) + if k == 1 { plain.get() } else { 0 };
        let settle = |e: &mut Effects<u8, u8>| {
            for k in e.due() {
                e.settle(&k, || read(k));
            }
        };
        for _ in 0..20 {
            settle(&mut e);
        }
        plain.set(2);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for i in 0..300u16 {
                m.borrow_mut().insert(9, i as u8);
                settle(&mut e);
            }
        }));
        super::super::check_effects(false);
        let msg = caught.expect_err("the stale value is found").downcast::<String>().map(|s| *s).unwrap_or_default();
        assert!(msg.contains("test effects: 1 kept Some(1)") && msg.contains("unstamped"), "{msg}");
    }

    // notes/engine.md, Quiet. Debug builds with the comparison on: a
    // `due` reading no change, as a follow only another thread's writes ran does, moves no
    // comparison schedule, so which keys are compared (and what their settles leave) is a
    // function of what was written, never of how often other threads ran the follow.
    #[cfg(debug_assertions)]
    #[test]
    fn a_due_reading_no_change_compares_nothing() {
        super::super::check_effects(true);
        let m: Stamped<u8, u8> = Stamped::default();
        let mut e: Effects<u8, u8> = Effects::new("test effects");
        e.want(1);
        for k in e.due() {
            e.settle(&k, || m.get(&k).copied().unwrap_or(0));
        }
        let given: Vec<Vec<u8>> = (0..300).map(|_| e.due()).filter(|d| !d.is_empty()).collect();
        super::super::check_effects(false);
        assert!(given.is_empty(), "dues with nothing written gave {given:?}");
    }
}
