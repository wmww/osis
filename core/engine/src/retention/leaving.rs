//! When bodies leave history, as events (spec/history.md §3 The setting; notes/engine-retention-history.md
//! Leaving history). Bodies of one aspect of a thing leave in the order they were replaced, so each such
//! aspect keeps the bodies in replaced order and a cursor: every place at or before it is out of
//! history (`Indexes::leave_from`). Where the cursor stands is a verdict (`judge`, a table of
//! stratum 5 over the aspects with a cursor): the last place that left by the setting now and the
//! memo clock, so a setting arriving, a row placed, a fire held and the clock passing a place's
//! leaving all move it, with no timer; the act (`settle`) moves the cursor there, telling each
//! place it passes. The places: a signal's fires by `ts` (`by_aspect`: a fire
//! is replaced when written); a value aspect's rows (`Indexes::leaving`), one per held valid
//! part replaced on a dated aspect (`history::Kept::dated`), at its replaced-at (a purged part
//! at its own `ts`), kept for parts out of history too (a setting heard late, stamped before they
//! left, may bring them back). A window passing walks the places that leave; a setting change
//! those that leave or come back; each once, reading no body and walking none that stays.
//!
//! A row is its part's replaced-at, exact (`bounds::held_date`): every reader of a dated part's
//! date reads its row (`bounds::dated_replaced_at`), and `date_due` dates again, at a
//! transaction's end, each part whose date the transaction may have moved.
//!
//! What leaving does: a value part is told to commit listeners (`listing`) and marked for
//! sync (its keep bound passed); a fire's body drops. A purge
//! request's header keeps its commit's parts to its purge floor (spec/history.md §8 Purge), a time
//! no setting moves, as an expiry: a per-part `T_KEPT` timer, armed at the floor when a value part
//! arrives (`on_parts`), and for a fire the walk reaches before it (as a purged fire's listing end,
//! `edits::settle`).

use super::{T_KEPT, history};
use crate::engine::records::{self, Rd, Wr};
use crate::engine::{Core, State, Tx};
use crate::error::{Error, Result};
use osis_base::{Ak, CommitId, Tid, Ts};
use osis_commit::FOREVER;
use osis_store::Shred;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included, Unbounded};

/// A place among an aspect's bodies in replaced order: replaced-at, commit.
pub(crate) type Place = (Ts, CommitId);

/// An aspect's cursor (`Indexes::leave_from`): the last place out of history (`None`: none).
pub(crate) type From = Option<Place>;

fn row_key(tid: &Tid, ak: &Ak, p: &Place) -> Vec<u8> {
    [records::aspect_key(records::LEAVING, tid, ak).as_slice(), &p.0.to_u64().to_be_bytes(), &p.1.0].concat()
}

/// When a body of `k` replaced at `ts` leaves history (wall ms): the first time at or after its
/// replacement at which the setting in force does not keep it (spec/history.md §3 In history), so
/// places leave in replaced order whatever the clock (`leaves_at` is monotone in replaced-at).
/// `leaves_at` reads one replaced under no history as out at once (0), also when replaced ahead of
/// the clock; here it leaves at its replacement, which only tells it late, never early. A body
/// under purge on replace (out when replaced) is scheduled as one that is not, so told late,
/// never early: the order stays one cursor.
fn leaves(k: &history::Kept, ts: Ts) -> u64 {
    k.leaves_at(Some(ts), Ts::MAX).max(ts.wall_ms().0)
}

/// Writes local row `key` (`val`; `None`: removed) in `ak`'s class.
fn put(tx: &mut Tx<'_>, ak: &Ak, key: &[u8], val: Option<&[u8]>) -> Result<()> {
    let memory = ak.ephemeral();
    tx.in_class(memory, |tx| {
        match val {
            Some(v) => tx.txn.put_local(key, v, Shred::No)?,
            None => drop(tx.txn.remove_local(key, Shred::No)?),
        }
        Ok(())
    })
}

fn put_row(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, p: Place) -> Result<()> {
    #[cfg(debug_assertions)]
    tx.core.unchecked_rows.insert((*tid, ak.clone()));
    tx.core.ix.leaving.insert((*tid, ak.clone()), p);
    tx.core.ix.dated.insert((p.1, *tid, ak.clone()), p.0);
    put(tx, ak, &row_key(tid, ak, &p), Some(&[]))
}

fn remove_row(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, p: Place) -> Result<()> {
    #[cfg(debug_assertions)]
    tx.core.unchecked_rows.insert((*tid, ak.clone()));
    tx.core.ix.leaving.remove(&(*tid, ak.clone()), &p);
    tx.core.ix.dated.remove(&(p.1, *tid, ak.clone()));
    put(tx, ak, &row_key(tid, ak, &p), None)
}

/// Sets `(tid, ak)`'s cursor (`None`: the aspect has none: nothing of it leaves in order).
fn set_from(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, f: Option<From>) -> Result<()> {
    let k = (*tid, ak.clone());
    if tx.core.ix.leave_from.get(&k).copied() == f {
        return Ok(());
    }
    let key = records::aspect_key(records::LEAVE_FROM, tid, ak);
    match f {
        Some(out) => {
            tx.core.ix.leave_from.insert(k, out);
            let mut w = Wr::new().u8(u8::from(out.is_some()));
            if let Some(p) = out {
                w = w.u64(p.0.to_u64()).raw(&p.1.0);
            }
            put(tx, ak, &key, Some(&w.take()))
        }
        None => {
            tx.core.ix.leave_from.remove(&k);
            put(tx, ak, &key, None)
        }
    }
}

/// The places of `(tid, ak)` in replaced order (`range`), a signal's fires or a value aspect's rows.
fn places<'a>(core: &'a State, tid: &Tid, ak: &Ak) -> Option<crate::engine::maps::Members<'a, (Tid, Ak), Place>> {
    let k = (*tid, ak.clone());
    if ak.signal() { core.ix.by_aspect.get(&k) } else { core.ix.leaving.get(&k) }
}

/// Whether value part `(tid, ak)` of `c` is out of history: its row at or before the cursor.
pub(crate) fn out_of_history(core: &Core, c: &CommitId, tid: &Tid, ak: &Ak) -> bool {
    let Some(ts) = core.ix.dated.get(&(*c, *tid, ak.clone())) else { return false };
    core.ix.leave_from.get(&(*tid, ak.clone())).copied().flatten().is_some_and(|last| (*ts, *c) <= last)
}

/// The first place of `(tid, ak)` past `out`.
fn first_after(core: &State, tid: &Tid, ak: &Ak, out: Option<Place>) -> Option<Place> {
    let s = places(core, tid, ak)?;
    match out {
        Some(p) => s.range((Excluded(p), Unbounded)).next().copied(),
        None => s.iter().next().copied(),
    }
}

/// Tells that part `(tid, ak)` of `c` left or came back into history: listeners, and node-sync
/// (its keep bound moved past the clock).
fn moved(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, c: &CommitId) {
    if crate::engine::listing::listened(tx.core, tid, ak) {
        tx.core.commits_named(*tid, ak.clone(), *c);
    }
}

/// Place `p` of `(tid, ak)` left history at `now` (its setting's bound passed): a value part is
/// told, a held fire's body drops; a fire its commit's purge floor keeps gets a timer at the floor.
fn left(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, p: Place, now: u64) -> Result<()> {
    drop(osis_base::costs::span("leaving: place left"));
    let c = p.1;
    let Some(m) = tx.core.ix.commits.get(&c) else { return Ok(()) };
    let Some(ai) = m.aspect(tid, ak) else { return Ok(()) };
    let h = m.header.clone();
    let held = m.holds(ai);
    let floor = osis_commit::retention::purge_keep_until(&h).filter(|t| *t > now);
    if !ak.signal() {
        // one its purge floor keeps listed is told again then, by its floor's timer (`on_parts`)
        moved(tx, tid, ak, &c);
        // out of history it counts for the compaction trigger, as when applied
        if held {
            let memory = tx.is_memory_commit(&c);
            tx.in_class(memory, |tx| match tx.get_commit(&c)? {
                Some(blob) => crate::retention::compact::Trigger::counts(tx, &c, tid, ak, &blob, ai),
                None => Ok(()),
            })?;
        }
        return Ok(());
    }
    if !held {
        return Ok(());
    }
    match floor {
        Some(t) => tx.put_timer(t, &c, ai, T_KEPT),
        None => {
            super::drop_part(tx, &c, ai)?;
            crate::engine::edits::time_passed(tx, &c, ai);
            Ok(())
        }
    }
}

/// Signal `(tid, ak)` lost a fire: with none left held its cursor goes (every fire held later is
/// placed afresh, `fire_held`), so a signal leaves no row once its fires are gone.
pub(crate) fn unplaced(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<()> {
    if !ak.signal() || places(tx.core, tid, ak).is_some_and(|s| !s.is_empty()) {
        return Ok(());
    }
    set_from(tx, tid, ak, None)
}

/// A fire `p` of signal `(tid, ak)` held, kept past `now` by its setting: with no cursor yet
/// every earlier fire is out (each held one kept would have made one), so the cursor starts at
/// the fire before it; with one, the leaving verdict moves it (`judge`).
pub(crate) fn fire_held(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, p: Place) -> Result<()> {
    let k = history::of(tx.core, tid, ak);
    let now = tx.now().0;
    if leaves(&k, p.0) <= now || tx.core.ix.leave_from.contains_key(&(*tid, ak.clone())) {
        return Ok(());
    }
    let out = places(tx.core, tid, ak).and_then(|s| s.range(..p).next_back().copied());
    set_from(tx, tid, ak, Some(out))
}

/// The row of value part `(tid, ak)` of `c`: a held valid part, its own writes live, at its replaced-at
/// (`bounds::held_date`), a purged one at its own `ts`; `None`: no row (not held, invalid, live).
fn row_at(tx: &mut Tx<'_>, c: &CommitId, tid: &Tid, ak: &Ak) -> Result<Option<Ts>> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(None) };
    let Some(ai) = m.aspect(tid, ak) else { return Ok(None) };
    if !m.valid_at(ai) {
        return Ok(None);
    }
    let h = m.header.clone();
    if m.holds(ai) && !m.own_gone(ai) {
        return super::bounds::held_date(tx, c, tid, ak);
    }
    Ok(super::purged_by(&mut crate::engine::judge::Judge::of(tx), &h, c, ai)?.map(|_| h.ts))
}

/// What of a part its aspect's rows follow: held, valid, and its form (`bounds::Form`: as a
/// leftover, bare).
type Noted = (bool, bool, super::bounds::Form);

/// `Noted` of part `ai` of `m`.
fn noted(m: &crate::engine::Meta, ai: usize) -> Noted {
    (m.holds(ai), m.valid_at(ai), (m.stripped(ai), m.own_gone(ai)))
}

/// Whether a dated aspect's rows may lag its held set in the running transaction: a commit with
/// a part on it changed (`Commits::changed_on`), or it was rebuilt (`ToDate::has`), since the
/// rows were last dated (`date_due`). Two lookups, whatever the transaction changed.
pub(crate) fn dating_due(core: &Core, tid: &Tid, ak: &Ak) -> bool {
    core.to_date.has(tid, ak) || core.ix.commits.changed_on(tid, ak)
}

/// Dated aspects whose every part's replaced-at the running transaction may have moved (a
/// rebuild; `true`: turned dated, a row landing in history told), dated whole at its end
/// (`date_due`): a list cut back to a mark's length by a rollback, and its aspects counted, so
/// `has` is one lookup.
#[derive(Clone, Default)]
pub(crate) struct ToDate {
    list: Vec<(Tid, Ak, bool)>,
    on: BTreeMap<(Tid, Ak), usize>,
    /// How many were pushed in the running transaction, those a pass took included, and on
    /// which aspects (one a rollback cut stays: a superset).
    pushes: usize,
    pushed: BTreeSet<(Tid, Ak)>,
}

impl ToDate {
    pub(crate) fn push(&mut self, tid: Tid, ak: Ak, tell: bool) {
        *self.on.entry((tid, ak.clone())).or_default() += 1;
        self.pushed.insert((tid, ak.clone()));
        self.list.push((tid, ak, tell));
        self.pushes += 1;
    }
    pub(crate) fn len(&self) -> usize {
        self.list.len()
    }
    /// The aspects pushed in the running transaction.
    pub(crate) fn pushed_aspects(&self) -> impl Iterator<Item = &(Tid, Ak)> {
        self.pushed.iter()
    }
    /// Cuts the list back to its first `n` (a rollback to a mark).
    pub(crate) fn truncate(&mut self, n: usize) {
        for (t, a, _) in self.list.drain(n.min(self.list.len())..) {
            let k = (t, a);
            if let Some(c) = self.on.get_mut(&k) {
                *c -= 1;
                if *c == 0 {
                    self.on.remove(&k);
                }
            }
        }
    }
    /// The list, emptied.
    pub(crate) fn take(&mut self) -> Vec<(Tid, Ak, bool)> {
        self.on.clear();
        std::mem::take(&mut self.list)
    }
    pub(crate) fn clear(&mut self) {
        self.take();
        self.pushes = 0;
        self.pushed.clear();
    }
    /// Whether `(tid, ak)` was pushed since the transaction began, taken or not.
    pub(crate) fn pushed(&self, tid: &Tid, ak: &Ak) -> bool {
        self.pushed.contains(&(*tid, ak.clone()))
    }
    /// How many were pushed since the transaction began (`clear`), taken or not.
    pub(crate) fn pushes(&self) -> usize {
        self.pushes
    }
    /// Whether `(tid, ak)` is listed. Debug builds check it against the list.
    pub(crate) fn has(&self, tid: &Tid, ak: &Ak) -> bool {
        let has = self.on.contains_key(&(*tid, ak.clone()));
        debug_assert_eq!(has, self.list.iter().any(|(t, a, _)| t == tid && a == ak), "to_date's count of {tid:?} {ak:?}");
        has
    }
}

/// At a transaction's end: each dated aspect's rows follow its held set, so a row is its part's
/// replaced-at (`bounds::held_date`), exact. Every changed aspect's held writes, dated or not,
/// are brought up to date with the commits the transaction changed (`bounds::settle_index`: each body joined or left
/// costs its own writes and those whose death it moves), and the parts rowed again are the
/// changed ones and those whose date that moved (`Core::dates_moved`): O(what the change
/// supersedes), whatever the aspect's history. Where the aspect was rebuilt (`Core::to_date`: a
/// validity flip, an un-merge) or turned dated (`true`, also on a dated aspect with no cursor
/// yet: a row landing in history is told), every part is rowed again: O(the aspect's parts) row
/// reads, no body read but to build held writes it has none of. A row that moves is marked for
/// node-sync, and told where it crosses the clock; the cursor follows by its verdict (`judge`). A transaction's end dates twice: the held
/// writes say which bodies they hold, so a later pass follows what changed since the earlier.
/// Debug builds check the rows written against the state (`check_rows`).
pub(crate) fn date_due(tx: &mut Tx<'_>) -> Result<()> {
    // per aspect: whole (telling rows landing in history), or the changed commits
    let mut whole: BTreeMap<(Tid, Ak), bool> = BTreeMap::new();
    for (t, a, tell) in tx.core.to_date.take() {
        *whole.entry((t, a)).or_default() |= tell;
    }
    let mut changed: BTreeMap<(Tid, Ak), BTreeSet<CommitId>> = BTreeMap::new();
    for (id, old) in tx.core.st.ix.commits.before() {
        let new = tx.core.st.ix.commits.get(id);
        let Some(view) = new.or(old).map(|m| m.view.clone()) else { continue };
        for (ai, a) in view.aspects.iter().enumerate() {
            if a.ak.signal() {
                continue;
            }
            #[cfg(debug_assertions)]
            tx.core.unchecked_rows.insert((a.tid, a.ak.clone()));
            if old.map(|m| noted(m, ai)) != new.map(|m| noted(m, ai)) {
                changed.entry((a.tid, a.ak.clone())).or_default().insert(*id);
            }
        }
    }
    // a signal's fires are placed by their own `ts`, never dated
    for (t, a, c) in tx.core.bodies_rewritten.iter().chain(&tx.core.dates_moved).filter(|x| !x.1.signal()) {
        changed.entry((*t, a.clone())).or_default().insert(*c);
    }
    let keys: BTreeSet<(Tid, Ak)> = whole.keys().chain(changed.keys()).cloned().collect();
    let now = tx.now().0;
    for (tid, ak) in keys {
        let k = history::of(tx.core, &tid, &ak);
        let key = (tid, ak.clone());
        // kept by a setting with no cursor: turned dated in this transaction (before the
        // leaving table gave it one, `settle`), its rows not kept so far
        let fresh = k.keeps() && !tx.core.ix.leave_from.contains_key(&key);
        let tell = if fresh { Some(true) } else { whole.get(&key).copied() };
        let every = |core: &Core| -> BTreeSet<CommitId> {
            let mut on: BTreeSet<CommitId> = core.ix.by_aspect.get(&key).into_iter().flatten().map(|x| x.1).collect();
            on.extend(core.ix.leaving.get(&key).into_iter().flatten().map(|p| p.1));
            on
        };
        super::bounds::settle_index(tx, &tid, &ak)?;
        let on: BTreeSet<CommitId> = if !k.dated() {
            tx.core.ix.leaving.get(&key).into_iter().flatten().map(|p| p.1).collect()
        } else if tell.is_some() {
            every(tx.core)
        } else {
            let mut on = changed.remove(&key).unwrap_or_default();
            on.extend(tx.core.dates_moved.iter().filter(|x| x.0 == tid && x.1 == ak).map(|x| x.2));
            on
        };
        #[cfg(debug_assertions)]
        let mut checks = Vec::new();
        for c in on {
            let old = tx.core.ix.dated.get(&(c, tid, ak.clone())).copied();
            let new = if k.dated() { row_at(tx, &c, &tid, &ak)? } else { None };
            if old == new {
                continue;
            }
            drop(osis_base::costs::span("leaving: row dated"));
            #[cfg(debug_assertions)]
            if k.dated() {
                checks.push((c, new));
            }
            // a part replaced or dropped is told by its own change (`listing_moved`,
            // `commit_changes`); a row dated anew, where it crosses the clock
            let was = old.is_some_and(|o| leaves(&k, o) > now);
            let crossed = (old.is_some() || tell == Some(true)) && was != new.is_some_and(|n| leaves(&k, n) > now);
            if let Some(t) = old {
                remove_row(tx, &tid, &ak, (t, c))?;
            }
            if let Some(t) = new {
                put_row(tx, &tid, &ak, (t, c))?;
                // an aspect with a row has a cursor, its verdict placing it (`judge`)
                if !tx.core.ix.leave_from.contains_key(&key) {
                    set_from(tx, &tid, &ak, Some(None))?;
                }
            }
            if crossed && crate::engine::listing::listened(tx.core, &tid, &ak) {
                tx.core.commits_named(tid, ak.clone(), c);
            }
        }
        #[cfg(debug_assertions)]
        check_rows(tx, &tid, &ak, &checks)?;
        if fresh && !tx.core.ix.leave_from.contains_key(&key) {
            set_from(tx, &tid, &ak, Some(None))?;
        }
    }
    Ok(())
}

/// Debug builds: each row `new` of a held valid part of `(tid, ak)` of commit `c` in `rows`,
/// dated from the held writes, is its date by the state's deaths (`bounds::whole_dates`: the
/// part joined into a copy of the state at its positions). A test hook wrote states no body
/// gives (`Core::unchecked_tx`): no check reads them.
#[cfg(debug_assertions)]
fn check_rows(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, rows: &[(CommitId, Option<Ts>)]) -> Result<()> {
    if tx.core.unchecked_tx {
        return Ok(());
    }
    let (mut parts, mut want) = (Vec::new(), Vec::new());
    for (c, new) in rows {
        let Some(m) = tx.core.ix.commits.get(c) else { continue };
        let Some(ai) = m.aspect(tid, ak) else { continue };
        if m.valid_at(ai) && m.holds(ai) && !m.own_gone(ai) {
            parts.push((*c, ai));
            want.push(*new);
        }
    }
    if parts.is_empty() {
        return Ok(());
    }
    let whole = super::bounds::unseen(tx, |tx| super::bounds::whole_dates(tx, tid, ak, &parts))?;
    for ((c, _), (new, whole)) in parts.iter().zip(want.iter().zip(whole)) {
        assert_eq!(*new, whole, "{c:?} on {tid:?} {ak:?}: dated from the held writes vs the state's deaths");
    }
    Ok(())
}

/// Debug builds: the held writes of `(tid, ak)` are those of its held bodies
/// (`bounds::index_exact`), every held part has its row at `row_at` (none where the aspect is
/// not dated), and no other row is left.
#[cfg(debug_assertions)]
fn rows_exact_on(tx: &mut Tx<'_>, key: &(Tid, Ak), when: &str) -> Result<()> {
    let (tid, ak) = (&key.0, &key.1);
    let dated = history::of(tx.core, tid, ak).dated();
    // dates from the held bodies joined from nothing, not from the rows kept
    let fresh = super::bounds::index_exact(tx, tid, ak, when)?;
    let fresh = dated.then_some(fresh);
    let mut on: BTreeSet<CommitId> = tx.core.ix.by_aspect.get(key).into_iter().flatten().map(|x| x.1).collect();
    on.extend(tx.core.ix.leaving.get(key).into_iter().flatten().map(|p| p.1));
    for c in on {
        let want = match (&fresh, tx.core.ix.commits.get(&c).and_then(|m| Some((m, m.aspect(tid, ak)?)))) {
            (Some(f), Some((m, ai))) if m.valid_at(ai) && m.holds(ai) && !m.own_gone(ai) => f.date(&c),
            (Some(_), Some((m, ai))) if m.valid_at(ai) => {
                let h = m.header.clone();
                super::purged_by(&mut crate::engine::judge::Judge::of(tx), &h, &c, ai)?.map(|_| h.ts)
            }
            _ => None,
        };
        assert_eq!(tx.core.ix.dated.get(&(c, *tid, ak.clone())).copied(), want, "{when}: {c:?} on {tid:?} {ak:?}: its row vs its date from the held set");
    }
    Ok(())
}

/// Debug builds, at the end of the engine's history (with the index check, `Engine::check_index`,
/// never per transaction): every held part of each aspect of `keys` (`Core::unchecked_rows`:
/// those whose rows a transaction wrote or should have written since the last check) has its row
/// at `row_at`, and no other row is left, so no dating missed a part whose date moved. Each row
/// written is checked against the state where it is dated (`check_rows`), not here.
#[cfg(debug_assertions)]
pub(crate) fn rows_exact(tx: &mut Tx<'_>, keys: &BTreeSet<(Tid, Ak)>) -> Result<()> {
    super::bounds::unseen(tx, |tx| keys.iter().filter(|k| !k.1.signal()).try_for_each(|key| rows_exact_on(tx, key, "end of history")))
}

/// Reads the rows and cursors at open (`apply::load`); a row of a commit no longer held there
/// (its records changed outside the indexes) goes.
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let rows = tx.scan_rows(records::LEAVING, |k, _| {
        let mut r = Rd::new(k);
        let (tid, ak) = (r.tid()?, r.ak()?);
        let ts = Ts::from_u64(r.u64()?).ok_or(Error::Corrupt("leaving row"))?;
        let c = CommitId(r.arr()?);
        r.end()?;
        Ok((tid, ak, (ts, c)))
    })?;
    for (tid, ak, p) in rows {
        if tx.core.ix.commits.get(&p.1).is_some_and(|m| m.aspect(&tid, &ak).is_some()) {
            tx.core.ix.leaving.insert((tid, ak.clone()), p);
            tx.core.ix.dated.insert((p.1, tid, ak), p.0);
        } else {
            put(tx, &ak, &row_key(&tid, &ak, &p), None)?;
        }
    }
    let froms = tx.scan_rows(records::LEAVE_FROM, |k, v| {
        let mut r = Rd::new(k);
        let (tid, ak) = (r.tid()?, r.ak()?);
        let mut r = Rd::new(&v);
        let out = if r.u8()? == 1 { Some((Ts::from_u64(r.u64()?).ok_or(Error::Corrupt("leaving cursor"))?, CommitId(r.arr()?))) } else { None };
        r.end()?;
        Ok(((tid, ak), out))
    })?;
    for (k, f) in froms {
        tx.core.ix.leave_from.insert(k, f);
    }
    tx.core.timer_floor = 0;
    Ok(())
}

/// Forgets the held writes and leaving rows of the aspects `keys` (rows of those without a
/// cursor are skipped); a part still held there is dated again at the transaction's end
/// (`date_due`).
pub(crate) fn forget_aspects(tx: &mut Tx<'_>, keys: impl IntoIterator<Item = (Tid, Ak)>) -> Result<()> {
    for (tid, ak) in keys {
        if !ak.signal() {
            super::bounds::drop_index(tx, &tid, &ak)?;
        }
        if !tx.core.ix.leave_from.contains_key(&(tid, ak.clone())) {
            continue;
        }
        #[cfg(debug_assertions)]
        tx.core.unchecked_rows.insert((tid, ak.clone()));
        let rows: Vec<Place> = tx.core.ix.leaving.get(&(tid, ak.clone())).into_iter().flatten().copied().collect();
        for p in rows {
            remove_row(tx, &tid, &ak, p)?;
        }
        set_from(tx, &tid, &ak, None)?;
        tx.core.to_date.push(tid, ak, false);
    }
    Ok(())
}

/// The leaving table's place in the fixed order (`memo::Verdicts`).
const STRATUM: u8 = 5;

/// The leaving table (`Tables::leaving`): whether each aspect has a cursor, and where it stands
/// now.
pub(crate) type Table = osis_base::memo::Verdicts<(Tid, Ak), Option<From>>;

/// A new table, its subjects the aspects with a cursor (`Indexes::leave_from`) and those with
/// held commits (`Indexes::by_aspect`).
pub(crate) fn table(ix: &crate::engine::Indexes) -> Table {
    osis_base::memo::Verdicts::new("leaving", STRATUM, ix.leave_from.feed(), ix.leave_from.removals()).also(ix.by_aspect.feed(), ix.by_aspect.removals())
}

/// Aspect `k`'s cursor now (`None`: it has none). A value aspect has one while its setting
/// timeline dates its bodies (`history::Kept::dated`); a signal while a fire is held kept
/// (`fire_held`, `unplaced`). It stands at the last of its places in replaced order that left
/// history by the setting now, the time read through the memo clock (`leaves` is monotone in
/// replaced-at, so the places out are a prefix, whichever place the walk starts from). Read from
/// the cursor held, back while it is in history, then on while the next place left: O(the
/// places it passes), and one confirming judgement after each act moves it.
fn judge(st: &State, k: &(Tid, Ak)) -> Option<From> {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("leaving: judged", 1);
    let (tid, ak) = (&k.0, &k.1);
    let kept = history::of(st, tid, ak);
    let held = st.ix.leave_from.get(k).copied();
    let mut out = match ak.signal() {
        true => held?,
        false if !kept.dated() => return None,
        false => held.flatten(),
    };
    // a place never leaving reads no time
    let left = |p: &Place| {
        let t = leaves(&kept, p.0);
        t < FOREVER && st.time.reached(t)
    };
    while let Some(p) = out.filter(|p| !left(p)) {
        out = places(st, tid, ak).and_then(|s| s.range(..p).next_back().copied());
    }
    while let Some(p) = first_after(st, tid, ak, out).filter(|p| left(p)) {
        out = Some(p);
    }
    Some(out)
}

/// Moves every cursor whose verdict moved there (`judge`): each place it passes forward left
/// history (`left`), each it passes back came back (`moved`, told). A value aspect turning dated
/// gets a cursor before its first place, every held part dated (`date_due`, a rare path: O(the
/// aspect's history)) and, under a setting, a row landing in history told; one turning undated
/// loses its rows (those in history told, as they leave) and its cursor. A memory transaction
/// acts on an ephemeral aspect alone (it writes no durable row): the rest are given again at the
/// next.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.leaving.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.leaving = Some(t);
        return Ok(());
    }
    let keys = t.due(tx, |tx, k| tx.core.ix.leave_from.contains_key(k) || tx.core.ix.by_aspect.contains_key(k), |tx, k| judge(crate::engine::judge::Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.leave_from.get(k) == v.as_ref());
    let memory_only = tx.txn.is_memory();
    let due: Vec<((Tid, Ak), Option<From>)> = keys.into_iter().filter(|k| !memory_only || k.1.ephemeral()).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.leaving = Some(t);
    let now = tx.now().0;
    for ((tid, ak), to) in due {
        #[cfg(debug_assertions)]
        tx.core.unchecked_rows.insert((tid, ak.clone()));
        let key = (tid, ak.clone());
        let Some(to) = to else {
            undated(tx, &tid, &ak)?;
            continue;
        };
        let from = match tx.core.ix.leave_from.get(&key).copied() {
            Some(f) => f,
            None => {
                if history::of(tx.core, &tid, &ak).keeps() {
                    tx.core.to_date.push(tid, ak.clone(), true);
                }
                set_from(tx, &tid, &ak, Some(None))?;
                None
            }
        };
        if to > from {
            let mut out = from;
            while let Some(p) = first_after(tx.core, &tid, &ak, out).filter(|p| Some(*p) <= to) {
                left(tx, &tid, &ak, p, now)?;
                out = Some(p);
            }
        } else {
            let lo = to.map_or(Unbounded, Excluded);
            let back: Vec<Place> = match (places(tx.core, &tid, &ak), from) {
                (Some(s), Some(f)) => s.range((lo, Included(f))).copied().collect(),
                _ => Vec::new(),
            };
            for p in back.into_iter().rev() {
                moved(tx, &tid, &ak, &p.1);
            }
        }
        set_from(tx, &tid, &ak, Some(to))?;
    }
    Ok(())
}

/// Value aspect `(tid, ak)` turned undated: its rows go, those in history told as they leave,
/// and its cursor.
fn undated(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<()> {
    let key = (*tid, ak.clone());
    let Some(out) = tx.core.ix.leave_from.get(&key).copied() else { return Ok(()) };
    let rows: Vec<Place> = tx.core.ix.leaving.get(&key).into_iter().flatten().copied().collect();
    for p in rows {
        if out.is_none_or(|o| p > o) {
            moved(tx, tid, ak, &p.1);
        }
        remove_row(tx, tid, ak, p)?;
    }
    set_from(tx, tid, ak, None)
}

/// When a cursor's verdict next turns by the time alone (`memo::Verdicts::next`).
pub(crate) fn next(core: &Core) -> Option<u64> {
    core.tables.leaving.as_ref().and_then(|t| t.next())
}
