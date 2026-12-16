//! The engine's own checks (`Engine::check_index`): memory against the store loaded afresh, and at
//! the end of an engine's history whatever its transactions left unchecked, in proportion to
//! what they changed.

use super::{Engine, Tx, blobs, facts, index, maps::Indexed};
#[cfg(debug_assertions)]
use crate::apply::validity::PermParts;
use crate::error::{Error, Result};
#[cfg(debug_assertions)]
use osis_base::Ak;
use osis_base::{CommitId, Tid, memo};
use osis_crypto::SeededRng;
#[cfg(debug_assertions)]
use std::collections::BTreeMap;
use std::collections::BTreeSet;
#[cfg(debug_assertions)]
use std::sync::{Arc, Mutex, PoisonError, atomic::{AtomicBool, Ordering}};

/// What an engine's end checks have yet to read of its history.
#[cfg(debug_assertions)]
#[derive(Default)]
pub(crate) struct Checks {
    /// A durable transaction changed a state or a commit's parts, or a transaction
    /// rolled back, since the end checks last ran (`end_checks`: at the drop).
    index_unchecked: bool,
    /// A transaction ran since `checked_verdicts` last did.
    verdicts_unchecked: bool,
    /// Commits this engine's transactions changed since the whole index check last
    /// ran (`whole_check_due`).
    changed_since_whole: u64,
    /// A transaction rolled back since the whole index check last ran: only it
    /// checks that memory is what the store loads.
    rolled_back: bool,
    /// The pasts this engine shares with copies (`Pasts`).
    pasts: Mutex<Pasts>,
    /// The wall time the last transaction ran at, which the index is as of
    /// (`check_index`).
    last_tx_wall: Option<u64>,
    /// A load (`load`) began and has not finished, so the core is half loaded and
    /// the drop checks nothing.
    loading: bool,
    /// An index was edited in memory past the store, so `check_index` does not run.
    #[cfg(test)]
    pub(crate) poked: bool,
    /// Set by a test (`Engine::check_every_tx`): `check_index` after every durable
    /// transaction and every rollback, not only at the end (to find the
    /// transaction that diverged, or to hold an input's every step to a fresh load).
    every_tx: bool,
}

/// What the end checks have yet to read of `Core`.
#[cfg(debug_assertions)]
#[derive(Clone, Default)]
pub(crate) struct Unchecked {
    /// The aspects valid whole joins or covered drops changed since the rebuild
    /// check last read them (`apply::check_rebuilt`), checked at the end of the engine's history
    /// (`Engine::checked_states`). A copy keeps them, but where it owes its original's whole check
    /// (`Engine::test_copy`).
    pub(crate) states: BTreeSet<(Tid, Ak)>,
    /// The aspects whose history rows a transaction wrote or should have written
    /// since the row check last read them (`retention::leaving::rows_exact`), checked at the end
    /// of the engine's history. A copy keeps them, as for `states`.
    pub(crate) rows: BTreeSet<(Tid, Ak)>,
    /// What a load from the commit records read of each role commit's grant writes
    /// (`apply::load`), for `Engine::check_index` to compare with the persisted rows.
    pub(crate) perm: BTreeMap<CommitId, PermParts>,
}

#[cfg(debug_assertions)]
impl Checks {
    /// A transaction committed at `now`, having changed `commits` commits and, if `changed`, a
    /// durable state or part.
    pub(super) fn committed(&mut self, now: u64, changed: bool, commits: u64) {
        self.last_tx_wall = Some(now);
        self.index_unchecked |= changed;
        self.verdicts_unchecked = true;
        self.changed_since_whole += commits;
        self.pasts.get_mut().unwrap_or_else(PoisonError::into_inner).current = None;
    }

    /// A transaction rolled back: memory must be what the store loads.
    pub(super) fn rolled_back(&mut self) {
        self.index_unchecked = true;
        self.rolled_back = true;
    }

    /// A load began, or finished.
    pub(super) fn load(&mut self, on: bool) {
        self.loading = on;
    }

    /// Whether `check_index` runs after each transaction.
    pub(super) fn each_tx(&self) -> bool {
        #[cfg(test)]
        if self.poked {
            return false;
        }
        self.every_tx && !self.loading
    }

    /// What a copy of the engine checks: where this one's work owes the whole check (`due`), the
    /// copies share its history as a past, checked once by whichever ends first (a cached world's
    /// original never ends); else each copy owes what changed since, as this one does. The
    /// verdict checks run inside the whole check alone: a copy owes them either way.
    pub(super) fn copied(&self, due: bool) -> Checks {
        let mut mine = self.pasts.lock().unwrap_or_else(PoisonError::into_inner);
        mine.all.retain(|p| !p.load(Ordering::Relaxed));
        let mut all = mine.all.clone();
        if mine.current.is_none() && due {
            let p = Arc::new(AtomicBool::new(false));
            mine.all.push(p.clone());
            mine.current = Some(p);
        }
        all.extend(mine.current.clone());
        Checks {
            index_unchecked: !due && self.index_unchecked,
            verdicts_unchecked: self.verdicts_unchecked,
            changed_since_whole: if due { 0 } else { self.changed_since_whole },
            rolled_back: false,
            pasts: Mutex::new(Pasts { all, current: None }),
            last_tx_wall: self.last_tx_wall,
            loading: self.loading,
            #[cfg(test)]
            poked: self.poked,
            every_tx: self.every_tx,
        }
    }
}

impl Engine {
    /// An open from the persisted index and a rebuild from the commit records each compute the
    /// indexes and role timelines this node holds (spec/validity.md §1.6: validity is
    /// a function of the held set), the open's load reading no blob (what a held
    /// record needs is in the store, whatever blobs expiry or a drop took; its sweep reads the
    /// `secrets.0` states whole, a paged one's pages too) and judging every part as held. Both load in a transaction that is dropped, so the store is as it was. Panics with the
    /// difference. Debug builds run it at the end of the engine's history (its drop), with the
    /// verdicts (`checked_verdicts`) and states (`checked_states`) left unchecked; tests call it
    /// where a reproducer's point is.
    #[doc(hidden)]
    pub fn check_index(&mut self) {
        let r = self.checked_index();
        assert!(r.is_ok(), "check_index: {:?}", r.err());
    }

    /// Debug builds: `check_index` after every transaction from now on (`Checks::every_tx`), so a
    /// test holds each step of an input to a fresh load, not only the input's end; nothing in
    /// release builds.
    #[doc(hidden)]
    pub fn check_every_tx(&mut self, on: bool) {
        #[cfg(debug_assertions)]
        {
            self.checks.every_tx = on;
        }
        let _ = on;
    }

    /// `check_index`, a store failure returned (every other failure panics, naming the engine
    /// copy: `NamesCopy`).
    fn checked_index(&mut self) -> Result<()> {
        #[cfg(debug_assertions)]
        let _named = NamesCopy("index check");
        #[cfg(debug_assertions)]
        {
            self.checked_verdicts();
            // the walk reads every held commit as the index says now: an input moved untouched
            // leaves it behind for good
            let behind = self.core.walk_behind(self.core.ix.commits.keys());
            assert!(behind.is_none(), "check_index: the walk reads {behind:?} behind the index");
            self.checked_changed()?;
        }
        // each filed part is held, under the key it is filed by (`retention::memory::index_part`)
        for ((c, ai), k) in self.core.ix.supersedable_at.iter() {
            let m = self.core.ix.commits.get(c);
            assert!(m.is_some_and(|m| m.holds(*ai) && self.core.ix.supersedable.contains(k, &(m.view.ts, *c))), "supersedable: {c:?} part {ai} filed but not held");
        }
        assert_eq!(self.core.ix.supersedable.entries().len(), self.core.ix.supersedable_at.iter().count(), "supersedable: one key per filed part");
        // and each held part of a plain memory commit that expires is filed, under its least
        // place: one left out is never superseded here, though it is at a holder that filed it
        let parts: Vec<(CommitId, usize)> = self.core.ix.commits.iter().filter(|(_, m)| crate::retention::memory::plain_memory(m) && m.header.expires.is_some()).flat_map(|(c, m)| (0..m.parts()).filter(|ai| m.holds(*ai)).map(move |ai| (*c, ai))).collect();
        for (c, ai) in parts {
            let least = self.read(|tx| crate::retention::memory::joined(tx, &c, ai))?.places().into_iter().next();
            assert_eq!(self.core.ix.supersedable_at.get(&(c, ai)).map(|k| &k.3), least.as_ref(), "supersedable: {c:?} part {ai} filed under its least place");
        }
        // link keys are derived: held exactly while `hold_link_key` or a followed link names them
        let named: BTreeSet<Tid> = self.core.held_link_keys.keys().chain(self.core.followed_links.all().values().filter_map(|l| l.as_ref())).copied().collect();
        assert_eq!(self.core.link_keys.keys().copied().collect::<BTreeSet<_>>(), named, "link keys: held or named by a followed link");
        // each chain flag as a walk of its whole chain afresh finds it (`retention::drops::Chains`)
        let wrong = memo::unrecorded(|| crate::retention::drops::chained_wrong(&self.core.st));
        assert!(wrong.is_none(), "check_index: chain flag of {wrong:?} differs from its walk");
        // the node closure is as of the last transaction: a role ending at an `until` since moves
        // it at the next one (`Engine::tick`), and a walk afresh now reads the clock past it
        #[cfg(debug_assertions)]
        let settled = self.checks.last_tx_wall.is_none_or(|w| w == self.wall().0);
        #[cfg(not(debug_assertions))]
        let settled = true;
        match if settled { self.checked_closure() } else { Ok(()) } {
            Err(e @ Error::Store(_)) => return Err(e),
            r => assert!(r.is_ok(), "node closure walked afresh: {:?}", r.err()),
        }
        // the index is as of the last transaction: what the clock turned since has not acted
        #[cfg(debug_assertions)]
        let at = self.checks.last_tx_wall.unwrap_or(self.core.time.now());
        #[cfg(not(debug_assertions))]
        let at = self.core.time.now();
        // every stored fact as held, each row in its owner's class
        memo::unrecorded(|| {
            self.read(|Tx { core, txn, .. }| {
                core.ix.checked(&core.ix, txn)?;
                facts::check_records(&core.ix, txn)
            })
        })?;
        for rebuild in [false, true] {
            let mut fresh = self.blank_core((at, self.core.mono));
            // the store's records decoded as this node keeps them: a decode is a function of
            // the record's bytes, compared at each hit (`decoded`), so judging is all redone
            fresh.decoded = std::mem::take(&mut self.core.decoded);
            fresh.link_keys = self.core.link_keys.clone();
            // a link followed is synced, so its grants count (`rotation::role_here`)
            fresh.followed_links = self.core.followed_links.clone();
            let mut rng = SeededRng::from_u64(0);
            let mut store_rng = SeededRng::from_u64(0);
            let load = || -> Result<Option<u64>> {
                let txn = self.store.transaction(&mut store_rng)?;
                let mut tx = Tx { txn, blobs: blobs::Cipher::new(&*self.blobs, &self.blob_stamps, 0), core: &mut fresh, rng: &mut rng, bound: None, held_pages: Default::default(), publishing: Vec::new(), random: Vec::new() };
                // a transaction that left the index stale (`index::invalidate`: commit records
                // changed outside the in-memory indexes) is followed by a reload
                if !index::current(&mut tx)? {
                    return Ok(None);
                }
                crate::apply::load(&mut tx, rebuild)?;
                // what the load read of blobs: none but a rebuild's
                let loaded = tx.blobs.reads;
                // then the open's sweep (`Engine::load`; a rebuild's load runs it): every
                // `secrets.0` state and pending commit's boxes read whole again, so a live index
                // lacking what they give now fails here, not only after a restart; a state
                // stored as a paged part reads its pages, held with the part
                if !rebuild {
                    crate::flows::reopen_all(&mut tx)?;
                }
                // the persisted grants rows are what the role commits' records read, one each
                #[cfg(debug_assertions)]
                if rebuild {
                    let mut rows = index::load_perm(&mut tx)?;
                    for (id, parts) in std::mem::take(&mut tx.core.unchecked.perm) {
                        assert_eq!(rows.remove(&id), Some(parts), "node/perm row of {id:?} is stale");
                    }
                    assert!(rows.is_empty(), "node/perm rows without a role commit: {:?}", rows.keys().collect::<Vec<_>>());
                }
                Ok(Some(loaded))
            };
            // its work is not the measured code's (scale checks count work)
            let r = osis_base::costs::paused(|| osis_perm::uncounted(load));
            // what it decoded is the store's as well (the load's transaction is dropped: a
            // record it wrote moved its stamp, so nothing it kept matches)
            self.core.decoded = std::mem::take(&mut fresh.decoded);
            let at = if rebuild { "rebuilt from the commit records" } else { "opened from the persisted index" };
            if let Err(e @ Error::Store(_)) = r {
                return Err(e);
            }
            assert!(r.is_ok(), "{at}: {:?}", r.err());
            let Ok(Some(reads)) = r else { return Ok(()) };
            assert!(rebuild || reads == 0, "{at}: {reads} blob reads");
            // compared typed; the digests' text only for the message
            if !self.core.same_index(&fresh) {
                let d = self.core.index_digest().first_diff(&fresh.index_digest());
                assert!(d.is_none(), "{at} (want: this node's live index, got: its store loaded afresh), the {}", d.unwrap_or_default());
                assert_eq!(fresh.perm_digest(false), self.core.perm_digest(false), "{at}: role timelines");
            }
            // the secrets each pending commit awaits, kept as its reads go (`apply::keys::reread_pending`),
            // are what reading every pending commit afresh finds not held: none held is missed
            for (c, live) in self.core.ix.pend_awaited.iter() {
                if fresh.ix.pending.contains_key(c) {
                    assert_eq!(Some(live), fresh.ix.pend_awaited.get(c), "{at}: the secrets pending {c:?} awaits");
                }
            }
            for (c, got) in fresh.ix.pend_awaited.iter() {
                if self.core.ix.pending.contains_key(c) {
                    assert_eq!(self.core.ix.pend_awaited.get(c), Some(got), "{at}: the secrets pending {c:?} awaits");
                }
            }
            if !rebuild {
                // Interim (issues/perm-eval-cost.md): an open reads every header to
                // give the walk its delta facts (`validity::reading`), until the walk's store is
                // the engine's index; then: no header of an unlinked commit is decoded
                assert_eq!(crate::apply::validity::misjudged(&fresh), None, "{at}: judged anew");
            }
        }
        #[cfg(debug_assertions)]
        self.checked_whole();
        Ok(())
    }

    /// Debug builds: what changed since the end checks last ran, checked in proportion to it:
    /// each aspect a transaction joined or dropped into holds its bodies' join
    /// (`checked_states`), and each aspect whose rows a transaction wrote or should have has a
    /// row for every held part and no other (`leaving::rows_exact`).
    #[cfg(debug_assertions)]
    fn checked_changed(&mut self) -> Result<()> {
        self.checked_states()?;
        let rows = std::mem::take(&mut self.core.unchecked.rows);
        osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.read(|tx| crate::retention::leaving::rows_exact(tx, &rows)))))?;
        self.checks.index_unchecked = false;
        Ok(())
    }

    /// Debug builds: the whole index check ran, so this engine's history and every past shared
    /// with its copies is checked (`whole_check_due`).
    #[cfg(debug_assertions)]
    fn checked_whole(&mut self) {
        self.checks.changed_since_whole = 0;
        self.checks.rolled_back = false;
        let pasts = std::mem::take(self.checks.pasts.get_mut().unwrap_or_else(PoisonError::into_inner));
        for p in pasts.all.iter().chain(&pasts.current) {
            p.store(true, Ordering::Relaxed);
        }
    }

    /// Debug builds: whether the end checks run the whole index check (`check_index`, O(the
    /// history held)), so its cost stays in proportion to this engine's own work: where its
    /// transactions changed at least as many commits as it holds since the check last ran, where
    /// one rolled back (only the whole check compares memory with the store), or where a past it
    /// shares with a copy is not checked yet (a copied world's history, checked by the first of
    /// its copies to end). Otherwise only what changed is checked (`checked_changed`). Not
    /// caught but by the whole check: an index row derived wrongly from records other than those
    /// a transaction changed (one the incremental path should have rewritten when another record
    /// arrived), and memory left unlike the store where nothing rolled back.
    #[cfg(debug_assertions)]
    fn whole_check_due(&self) -> bool {
        let pasts = self.checks.pasts.lock().unwrap_or_else(PoisonError::into_inner);
        self.own_whole_due() || pasts.all.iter().any(|p| !p.load(Ordering::Relaxed))
    }

    /// Debug builds: whether this engine's own work since the whole index check last ran owes it
    /// (`whole_check_due`, pasts shared with copies aside).
    #[cfg(debug_assertions)]
    pub(crate) fn own_whole_due(&self) -> bool {
        self.checks.rolled_back || self.checks.changed_since_whole > 0 && self.checks.changed_since_whole >= self.core.ix.commits.len() as u64
    }

    /// Debug builds: the whole verdict checks, run at the end of the history (not per
    /// transaction: each costs O(everything held)) when a transaction ran since they last did.
    /// Every held commit's flags are what judging it now gives (`validity::misjudged`: what was
    /// not re-judged has not changed). Panics with the first difference.
    #[cfg(debug_assertions)]
    fn checked_verdicts(&mut self) {
        if !std::mem::take(&mut self.checks.verdicts_unchecked) {
            return;
        }
        let core = &self.core;
        osis_base::costs::paused(|| {
            osis_perm::uncounted(|| {
                memo::unrecorded(|| {
                    let d = crate::apply::validity::misjudged(core);
                    assert!(d.is_none(), "end of history: {} changed outside the re-judged set", d.unwrap_or_default());
                })
            })
        });
    }

    /// Debug builds: each aspect valid joins or covered drops changed since the rebuild check
    /// last read it (`Unchecked::states`) holds exactly the join of its held bodies
    /// (`apply::check_states`), read in a transaction dropped after. Panics with the difference; a failing read returned.
    #[cfg(debug_assertions)]
    fn checked_states(&mut self) -> Result<()> {
        let aspects = std::mem::take(&mut self.core.unchecked.states);
        if aspects.is_empty() {
            return Ok(());
        }
        osis_base::costs::paused(|| osis_perm::uncounted(|| memo::unrecorded(|| self.read(|tx| crate::apply::check_states(tx, aspects)))))
    }

    /// Debug builds: the end of the history's index checks: the whole check where due
    /// (`whole_check_due`), else what changed (`checked_changed`).
    #[cfg(debug_assertions)]
    fn end_checks(&mut self) -> Result<()> {
        if self.whole_check_due() {
            self.checked_index()
        } else if self.checks.index_unchecked {
            self.checked_changed()
        } else {
            Ok(())
        }
    }
}

/// Debug builds: the end of the engine's history checks what its transactions left unchecked
/// (`check_index`, `checked_states`), unless a panic is already unwinding.
#[cfg(debug_assertions)]
impl Drop for Engine {
    fn drop(&mut self) {
        // nor on a half-loaded core, nor on a closed node (its memory is what no open reads)
        if std::thread::panicking() || self.checks.loading || self.closed() {
            return;
        }
        // a by-hand replay inspecting a failing world (`OSIS_NO_END_CHECKS=1`)
        if !osis_base::testenv::end_checks() {
            return;
        }
        #[cfg(test)]
        if self.checks.poked {
            return;
        }
        let whole = self.whole_check_due();
        let r = self.end_checks();
        // a store that fails (a crash test's) has nothing to check
        assert!(matches!(r, Ok(()) | Err(Error::Store(_))), "end of history: {:?}", r.err());
        if r.is_ok() {
            // every held blob with a seal is made again byte for byte (notes/engine-store.md,
            // Blob seals): O(the blobs held), so with the whole index check
            if whole {
                let (_, failed) = self.check_seals();
                assert!(failed.is_empty(), "held blobs not made again from their seals at the end of history:\n{}", failed.join("\n"));
            }
            // every strip due is written in the transaction that makes it due
            let unwritten = self.unwritten_strips();
            assert!(unwritten.is_empty(), "strips due and not written at the end of history: {unwritten:?}");
        }
    }
}

/// Debug builds: the stretches of history an engine shares with its copies, each set once one
/// of the engines sharing it ran the whole index check, which read it (`whole_check_due`): a
/// copied world's history is checked once, by the first of its copies to end.
#[cfg(debug_assertions)]
#[derive(Default)]
pub(crate) struct Pasts {
    /// Every past not known checked: those this engine was copied with and those it gave copies.
    all: Vec<Arc<AtomicBool>>,
    /// The past up to now, given to copies taken since this engine's last transaction.
    current: Option<Arc<AtomicBool>>,
}

/// Debug builds: a check failing past it prints which engine copy it failed in
/// (`osis_base::trace::copy()`), as the panic unwinds: copies of one node (a world played twice, a
/// shrink's candidates, the reference twins) share its tid and session.
#[cfg(debug_assertions)]
struct NamesCopy(&'static str);

#[cfg(debug_assertions)]
impl Drop for NamesCopy {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("{} failed in engine copy {}", self.0, osis_base::trace::copy());
        }
    }
}
