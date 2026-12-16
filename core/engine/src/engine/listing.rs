//! Listing commits (notes/api.md Commits): which parts of a commit are listed, each read from its
//! own body whatever the state says of it; the commits listed at a set of aspects, paged by
//! `(ts, ID)` off `by_aspect` (a page costs the places it walks, no walk of the rest); and which
//! commits changed (`tell_changed`).
//!
//! The listing rule, one at every address: a part is listed while it is in its aspect's read (a
//! write of its own live, `delta_live`) or kept by its own aspect's history until its keep bound
//! (`body_history_keep`), a purged part while a body of it replaced at its own `ts` would be
//! in history (by its header and the setting alone, never past its expiry), or this node's own
//! invalid write. Replaced with no history kept, expired, dropped (compacted), another node's
//! invalid write: not listed, whatever this node still holds. So every node holding the same
//! commits lists the same ones.

use super::judge::Judge;
use super::{Core, Engine, State, Tx};
use osis_base::memo::Verdicts;
use crate::error::Result;
use osis_base::{Ak, CommitId, Tid, Ts, Value, Time};
use osis_commit::{Header, Kind};
use crate::events::{CommitChange, Event};
use imbl::{OrdMap, OrdSet};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::ops::Bound::{Excluded, Unbounded};

/// A place among an aspect's commits. `CommitPos::time(ts)` is one before every commit stamped `ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitPos {
    pub ts: Ts,
    pub id: CommitId,
}

impl CommitPos {
    pub fn time(ts: Ts) -> CommitPos {
        CommitPos { ts, id: CommitId([0; 32]) }
    }
}

/// Where a page starts, and which way it goes: `Newest` and `Before` towards older commits,
/// `Oldest` and `After` towards newer ones. Neither bound counts itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitFrom {
    Newest,
    Oldest,
    Before(CommitPos),
    After(CommitPos),
}

impl CommitFrom {
    fn newer(&self) -> bool {
        matches!(self, CommitFrom::Oldest | CommitFrom::After(_))
    }
}

/// The places held on an aspect a walk reads (`Engine::places_in`).
type PlacesOf<'a> = dyn Fn(&(Tid, Ak)) -> Option<super::Places<'a>> + 'a;

/// What is here of a part's body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PartBody {
    /// Its read (`None`: it holds no whole value, a removal). May hold links.
    Held(Option<Value>),
    /// Held, and past the byte bound asked for.
    TooLarge,
    /// A held purge request dropped it: the earliest by `(ts, ID)`.
    Purged(CommitId),
    /// Gone for another reason: expiry, a keep bound, compaction, invalid. Never listed.
    Dropped,
    /// Its header is here and its body is not.
    NotFetched,
}

/// One part of a commit, and what this node judged of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartRow {
    pub tid: Tid,
    pub ak: Ak,
    pub valid: bool,
    pub body: PartBody,
    /// The place of the version `body` reads, when an honored version replaces this fire
    /// (spec/history.md §7 Signals).
    pub version: Option<CommitPos>,
}

/// A commit, what its signed header says, with its listed parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitRow {
    pub id: CommitId,
    pub kind: Kind,
    /// The commit it reverts (a content commit's `undoes`).
    pub undoes: Option<CommitId>,
    pub purge_author: Tid,
    pub node: Tid,
    pub ts: Ts,
    pub received: Time,
    pub parts: Vec<PartRow>,
}

/// What this node holds of one commit's part on an aspect, listed or not (`Engine::held_parts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeldPart {
    pub id: CommitId,
    pub purge_author: Tid,
    pub ts: Ts,
    pub valid: bool,
    pub body: PartBody,
}

/// What is here of part `ai` of commit `c`, its body unread (`Here::Holds`).
pub(crate) enum Here {
    Holds,
    Purged(CommitId),
    Dropped,
    NotFetched,
}

/// What is here of part `ai` of commit `c`, listed or not, its body not read.
fn part_here(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Here> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(Here::Dropped) };
    // a bare leftover (expired, purged) shows as what took its writes, not as its read
    let holds = m.holds(ai) && !m.own_gone(ai);
    let dropped = m.body_gone(ai);
    let header = m.header.clone();
    Ok(if holds {
        if past_due(tx.core, &header, ai, tx.now().0) { Here::Dropped } else { Here::Holds }
    } else if let Some(by) = crate::retention::purged_by(&mut crate::engine::judge::Judge::of(tx), &header, c, ai)? {
        Here::Purged(by)
    } else if dropped {
        Here::Dropped
    } else {
        Here::NotFetched
    })
}

/// What is here of part `ai` of commit `c`, listed or not.
fn part_body(tx: &mut Tx<'_>, c: &CommitId, ai: usize, budget: usize) -> Result<PartBody> {
    Ok(match part_here(tx, c, ai)? {
        Here::Holds => held_body(tx, c, ai, budget)?,
        Here::Purged(by) => PartBody::Purged(by),
        Here::Dropped => PartBody::Dropped,
        Here::NotFetched => PartBody::NotFetched,
    })
}

/// Whether part `ai` of `c` on `(tid, ak)` is in accessible history at wall ms `now`: a write of it in
/// the aspect's read (`delta_live`: its own writes, never another part's of its body, which keeps
/// the bytes, not this part's listing) or kept by its own aspect's history
/// (`body_history_keep`). By headers and the state alone.
pub(crate) fn in_accessible_history(tx: &mut Tx<'_>, c: &CommitId, tid: &Tid, ak: &Ak, now: u64) -> Result<bool> {
    let Some(written) = tx.core.ix.commits.get(c).filter(|m| m.aspect(tid, ak).is_some()).map(|m| m.view.ts) else { return Ok(false) };
    let on_replace = tx.core.ix.on_replace.contains(&(*tid, ak.clone()), &(written, *c));
    if !on_replace && crate::retention::history::of(tx.core, tid, ak).kept_whenever_replaced(written, now) {
        return Ok(true);
    }
    // its history first: a row read, where liveness may read the body
    Ok(crate::retention::bounds::body_history_keep(tx, c, tid, ak)? > now || crate::retention::bounds::delta_live(tx, c, tid, ak)?)
}

/// Part `ai` of `c` as listed, `None` when it is not (the listing rule, above). `itself`: an
/// original or an honored version read as its own write, as a list of a fire's versions shows it.
fn listed_part(tx: &mut Tx<'_>, c: &CommitId, ai: usize, budget: usize, itself: bool) -> Result<Option<PartRow>> {
    let Some(a) = tx.core.ix.commits.get(c).and_then(|m| m.view.aspects.get(ai)) else { return Ok(None) };
    let (tid, ak) = (a.tid, a.ak.clone());
    // an honored version is listed under its original, not at its own place
    if !itself && super::edits::folded(tx.core, c, &tid, &ak) {
        return Ok(None);
    }
    let Some((valid, here)) = listed(tx, c, ai)? else { return Ok(None) };
    let newest = if itself { None } else { super::edits::newest_version(tx, c, ai, &tid, &ak, valid)? };
    let (at, here, version) = match newest {
        Some((v, vai, pos, h)) => ((v, vai), h, Some(pos)),
        None => ((*c, ai), here, None),
    };
    let body = match here {
        Here::Holds => held_body(tx, &at.0, at.1, budget)?,
        Here::Purged(by) => PartBody::Purged(by),
        Here::Dropped | Here::NotFetched => PartBody::NotFetched,
    };
    Ok(Some(PartRow { tid, ak, valid, body, version }))
}

/// Whether part `ai` of `c` is listed, with its validity and what is here of it; its body not
/// read. A purged part is listed while a body of it replaced at its own `ts` would be in history
/// and it is not past its expiry (`purged_keep`): judged from its header and the setting, as its
/// body and so the deaths of its writes are gone (its own `ts` is never later than its death, so
/// a purge never lists a part retention no longer kept).
pub(crate) fn listed(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Option<(bool, Here)>> {
    let me = tx.core.tid();
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(None) };
    let Some(a) = m.view.aspects.get(ai) else { return Ok(None) };
    let (tid, ak, valid, own) = (a.tid, a.ak.clone(), m.valid_at(ai), m.view.author == me);
    let edits = a.replaces.map(|o| (o, a.original_floor));
    if !valid && !own {
        return Ok(None);
    }
    // an edit of a fire below this node's floor (from before its grant without history) is a
    // version of a past fire: listed nowhere, as the fire is not (spec/history.md §7 Signals).
    // The floor is its writer's claim, judged where the node can: an original held here opened
    // at or above its floor is no past fire, whatever the edit says
    if let Some((o, f)) = edits {
        let floor = own_floor(tx.core, &tid);
        if f < floor && !opened_at(tx, &o, &tid, &ak, floor)? {
            return Ok(None);
        }
    }
    let here = part_here(tx, c, ai)?;
    let now = tx.now().0;
    let kept = match &here {
        Here::Dropped => false,
        _ if !valid => true,
        Here::Purged(_) => now < purged_keep(tx.core, c, ai),
        _ => in_accessible_history(tx, c, &tid, &ak, now)?,
    };
    Ok(kept.then_some((valid, here)))
}

/// This node's floor on `tid` (spec/keys.md §8, A party's floor): 0 on one never granted without history.
fn own_floor(core: &Core, tid: &Tid) -> u64 {
    core.created(tid).and_then(|_| core.epochs(tid)).map_or(0, |e| e.read.own_floor())
}

/// Whether held commit `o`'s part on `(tid, ak)` was opened (or, this node's own, written) under
/// an epoch of floor at least `floor` (`per_unit::opened::part_floor`).
fn opened_at(tx: &mut Tx<'_>, o: &CommitId, tid: &Tid, ak: &osis_base::Ak, floor: u64) -> Result<bool> {
    let Some(oai) = tx.core.ix.commits.get(o).and_then(|m| m.aspect(tid, ak)) else { return Ok(false) };
    Ok(crate::per_unit::opened::part_floor(tx, o, oai, tid)?.is_some_and(|f| f >= floor))
}

/// The wall ms before which purged part `ai` of `c` is listed: its keep rule counted from its own
/// `ts`, never past its own expiry or (a signal's) keep bound, where it would leave unpurged.
pub(crate) fn purged_keep(core: &State, c: &CommitId, ai: usize) -> u64 {
    let Some(m) = core.ix.commits.get(c) else { return 0 };
    let Some(a) = m.view.aspects.get(ai) else { return 0 };
    let purged = m.header.aspects.get(ai).is_some_and(|a| a.purge_on_replace);
    let keep = if purged { 0 } else { crate::retention::history::of(core, &a.tid, &a.ak).leaves_at(Some(m.view.ts)) };
    let h = &m.header;
    let due = h.expires.into_iter().chain(h.aspects.get(ai).filter(|a| a.ak.signal()).and_then(|a| crate::retention::signal_bound(core, h, a))).min();
    due.map_or(keep, |t| keep.min(t))
}

/// The listing ends table (notes/engine-verdicts.md, stratum 5): per drop table subject
/// (`retention::drops::subject`), the latest of the times past which its listing may end with
/// nothing held changing (`end`), which `tell_changed` would not see: its commit's expiry
/// (a purged part, gone already, is listed no more), a purge request's floor (a part it keeps
/// listed past its history), and a purged fire's listing end (`purged_keep`: one its floor keeps
/// held past it). Each read through the memo clock, so no timer: the act tells the commit's
/// listeners at each, and the versions of a fire read again (`edits::time_passed`). Places
/// leaving history by the setting alone are told by `retention::leaving`.
pub(crate) type Ends = Verdicts<(CommitId, usize), Option<u64>>;

super::group::indexes! {
/// What the listing ends table acted on.
pub struct Told {
    /// Per drop table subject the listing bound last told (the listing ends table's output,
    /// `Ends`). Never persisted: judged again at an open.
    at: super::maps::JMap<(CommitId, usize), u64> = apart,
}
}

impl Told {
    /// Part `k` is no subject any more.
    pub(crate) fn forget(&mut self, k: &(CommitId, usize)) {
        self.at.remove(k);
    }
}

/// The table's place in the fixed order (`memo::Verdicts`).
const STRATUM: u8 = 5;

/// A new table, its subjects the drop table's (`Subjects::parts`).
pub(crate) fn ends(subjects: &super::maps::JSet<(CommitId, usize)>) -> Ends {
    Verdicts::new("listing ends", STRATUM, subjects.feed(), subjects.removals())
}

/// The latest listing bound of part `k` the clock reached (`Ends`), `None`: none yet.
fn end(st: &State, k: &(CommitId, usize)) -> Option<u64> {
    // scale checks: judged only as what it reads moves
    osis_base::costs::count("listing ends: judged", 1);
    let m = st.ix.commits.get(&k.0)?;
    let a = m.view.aspects.get(k.1)?;
    let h = &m.header;
    let floor = osis_commit::retention::purge_keep_until(h);
    let fire = super::edits::durable_signal(&a.ak).then(|| purged_keep(st, &k.0, k.1));
    h.expires.into_iter().chain(floor).chain(fire).filter(|t| *t < osis_commit::FOREVER && st.time.reached(*t)).max()
}

/// Tells each part whose listing bound the clock passed since it was last told (`Ends`). A
/// memory transaction tells memory commits' parts only; the rest are given again at the next.
pub(crate) fn settle_ends(tx: &mut Tx<'_>) -> Result<()> {
    let Some(mut t) = tx.core.tables.listing_ends.take() else { return Ok(()) };
    if !t.may_be_due() {
        tx.core.tables.listing_ends = Some(t);
        return Ok(());
    }
    let keys = t.due(tx, |tx, k| tx.core.ix.drops.parts().contains(k), |tx, k| end(Judge::of(tx).st(), k), |tx, k, v| tx.core.ix.listing_told.at.get(k).copied() == *v);
    let memory_only = tx.txn.is_memory();
    let due: Vec<((CommitId, usize), Option<u64>)> = keys.into_iter().filter(|k| !memory_only || tx.core.ix.commits.get(&k.0).is_some_and(|m| m.view.memory)).filter_map(|k| t.verdict(&k).map(|v| (k, v))).collect();
    tx.core.tables.listing_ends = Some(t);
    for ((c, ai), v) in due {
        match v {
            Some(at) => {
                if let Some(a) = tx.core.ix.commits.get(&c).and_then(|m| m.view.aspects.get(ai)) {
                    let (tid, ak) = (a.tid, a.ak.clone());
                    tx.core.commits_named(tid, ak, c);
                    super::edits::time_passed(tx, &c, ai);
                }
                tx.core.ix.listing_told.at.insert((c, ai), at);
            }
            None => drop(tx.core.ix.listing_told.at.remove(&(c, ai))),
        }
    }
    Ok(())
}

/// The commits listed on `(tid, ak)` whose listing a change of its state may turn: every one
/// but those kept by an absolute bound (a setting keeping history until a time, or for good), whose
/// listing no state decides. Costs the commits held there, and a liveness read of each of the
/// rest.
fn listed_by_state(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<BTreeSet<CommitId>> {
    let now = tx.now().0;
    let on: Vec<CommitId> = tx.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|x| x.1).collect();
    let mut out = BTreeSet::new();
    let kept = crate::retention::history::of(tx.core, tid, ak);
    for c in on {
        drop(osis_base::costs::span("listing: commit judged"));
        let Some(m) = tx.core.ix.commits.get(&c) else { continue };
        let Some(ai) = m.aspect(tid, ak) else { continue };
        let on_replace = tx.core.ix.on_replace.contains(&(*tid, ak.clone()), &(m.view.ts, c));
        let fixed = !on_replace && kept.kept_whenever_replaced(m.view.ts, now);
        if !fixed && listed(tx, &c, ai)?.is_some() {
            out.insert(c);
        }
    }
    Ok(out)
}

/// Who listens to commit changes.
#[derive(Clone, Default)]
pub(crate) struct Listeners {
    /// Someone may listen (`Engine::watch_commits`).
    on: bool,
    /// Whether one is on a thing (`Engine::listen_commits`).
    of: Option<CommitListeners>,
}

/// Whether a commit listener is on a thing (`Engine::listen_commits`).
pub type CommitListeners = Arc<dyn Fn(&Tid) -> bool + Send + Sync>;

/// What the running transaction may have told commit listeners of, judged at its end.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Listed {
    /// Parts reading otherwise by a change no meta shows (`Core::commits_named`).
    told: OrdSet<(Tid, Ak, CommitId)>,
    /// Per listened aspect rebuilt whole (a validity flip, an un-merge, a drop), the commits
    /// listed there by state before it (`before_rebuild`).
    before: OrdMap<(Tid, Ak), BTreeSet<CommitId>>,
    /// Commits with a write a join superseded, on listened aspects (`note_killed`).
    killed: OrdSet<(Tid, Ak, CommitId)>,
}

impl Core {
    /// Queues `changes` as a commit event, if anyone may listen.
    pub(crate) fn commits_touched(&mut self, changes: Vec<(Tid, Ak, CommitId)>) {
        if self.listeners.on && !changes.is_empty() {
            self.events.queue(Event::Commits(Arc::new(changes.into_iter().map(|(t, a, id)| CommitChange::held(t, a, id)).collect())));
        }
    }

    /// Queues ephemeral signal fires (`CommitChange::fired`), if anyone may listen, and sends
    /// them: no transaction to wait for.
    pub(crate) fn commits_fired(&mut self, fired: Vec<CommitChange>) {
        if self.listeners.on && !fired.is_empty() {
            self.events.queue(Event::Commits(Arc::new(fired)));
        }
        self.events.flush();
    }

    /// Commit `c`'s part on `(tid, ak)` reads otherwise, by a change its meta does not show (its
    /// part gone already, now purged): told at the end of the transaction, with `tell_changed`.
    pub(crate) fn commits_named(&mut self, tid: Tid, ak: Ak, c: CommitId) {
        if self.listeners.on {
            self.work.listed.told.insert((tid, ak, c));
        }
    }
}

/// At the end of a transaction: the commits it changed whose part on an aspect holds or is
/// judged otherwise now (`Engine::commit_row`), per aspect, from the changed commits: O(commits
/// changed), in one place, whichever path changed them. Nothing without a commit watch: a fall of an aspect
/// would hold every commit of it here.
pub(crate) fn tell_changed(tx: &mut Tx<'_>) -> Result<()> {
    if !tx.core.listeners.on {
        return Ok(());
    }
    let state = |m: &super::Meta, ai: usize| (m.valid_at(ai), m.is_dropped(ai), m.stripped(ai), m.missing(ai));
    let mut out: BTreeSet<_> = std::mem::take(&mut tx.core.work.listed.told).into_iter().collect();
    // each changed commit's view (its last if gone) and whether it was held when the
    // transaction began
    let mut views: BTreeMap<CommitId, (Arc<super::View>, bool)> = BTreeMap::new();
    for (id, old) in tx.core.ix.commits.before() {
        let new = tx.core.ix.commits.get(id);
        let Some(m) = new.or(old) else { continue };
        views.insert(*id, (m.view.clone(), old.is_some()));
        for (ai, a) in m.view.aspects.iter().enumerate() {
            if old.map(|m| state(m, ai)) != new.map(|m| state(m, ai)) {
                out.insert((a.tid, a.ak.clone(), *id));
            }
        }
    }
    // an honored version reads only through its original, which `edits::settle` names when
    // the version changed: one shown alone neither before nor after is not told, so a
    // listener hears an edit once, under the original
    let start = tx.core.ix.originals.was_in();
    let mut told = Vec::with_capacity(out.len());
    for (t, ak, c) in out {
        let view = match views.get(&c) {
            Some((v, existed)) => Some((v.clone(), *existed)),
            None => tx.core.ix.commits.get(&c).map(|m| (m.view.clone(), true)),
        };
        if let Some((v, existed)) = view
            && super::edits::unheard(tx, &c, &v, &t, &ak, &start, existed)?
        {
            continue;
        }
        told.push((t, ak, c));
    }
    tx.core.commits_touched(told);
    Ok(())
}

/// Whether a commit listener may be on `(tid, ak)`: on the thing (`Engine::listen_commits`).
pub(crate) fn listened(core: &Core, tid: &Tid, ak: &Ak) -> bool {
    if !core.listeners.on || ak.signal() {
        return false;
    }
    let Some(on) = core.listeners.of.as_ref() else { return false };
    on(tid)
}

/// Before the state of `(tid, ak)` is written whole (a rebuild): the commits
/// listed there by it, when a commit listener may be on it (`listing_moved` compares them at the
/// end). The rare path, O(commits held there), as the rebuild itself is.
pub(crate) fn before_rebuild(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) -> Result<()> {
    let k = (*tid, ak.clone());
    if tx.core.work.listed.before.contains_key(&k) || !listened(tx.core, tid, ak) {
        return Ok(());
    }
    let l = listed_by_state(tx, tid, ak)?;
    tx.core.work.listed.before.insert(k, l);
    Ok(())
}

/// A join on `(tid, ak)` superseded a write of each of `on` (`retention::mark_killed`), judged
/// once the transaction ends.
pub(crate) fn note_killed(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, on: &BTreeSet<CommitId>) {
    if listened(tx.core, tid, ak) {
        tx.core.work.listed.killed.extend(on.iter().map(|c| (*tid, ak.clone(), *c)));
    }
}

/// At the end of a transaction: the commits on listened aspects whose listing it may have turned
/// are told (`Core::commits_named`). A join only takes writes away, so it can only make the
/// commits it superseded leave: each of those is told when it is listed no more. (A snapshot on
/// the aspect may carry a superseded write, so each is judged too; a stale one is told again, as
/// any event repeating a page is harmless.) A commit leaving when a later write replaces it
/// changes no meta of its own, which is why this exists. A rebuild can bring writes back, so it
/// compares the whole listing with the one before (`before_rebuild`).
pub(crate) fn listing_moved(tx: &mut Tx<'_>) -> Result<()> {
    for ((tid, ak), before) in std::mem::take(&mut tx.core.work.listed.before) {
        let after = listed_by_state(tx, &tid, &ak)?;
        for c in before.symmetric_difference(&after) {
            tx.core.commits_named(tid, ak.clone(), *c);
        }
    }
    for (tid, ak, c) in std::mem::take(&mut tx.core.work.listed.killed) {
        drop(osis_base::costs::span("listing: commit judged"));
        let Some(ai) = tx.core.ix.commits.get(&c).and_then(|m| m.aspect(&tid, &ak)) else { continue };
        if listed(tx, &c, ai)?.is_none() {
            tx.core.commits_named(tid, ak.clone(), c);
        }
    }
    Ok(())
}

/// Whether part `ai` of `h` is past its expiry or, a signal's, its keep bound: no read shows it,
/// held or not (this engine's next tick drops it).
fn past_due(core: &Core, h: &Header, ai: usize, now: u64) -> bool {
    h.expires.is_some_and(|t| t <= now) || crate::retention::past_signal_bound(core, h, ai, now)
}

/// The read of a held part, its pieces joined up to `budget` bytes.
fn held_body(tx: &mut Tx<'_>, c: &CommitId, ai: usize, budget: usize) -> Result<PartBody> {
    drop(osis_base::costs::span("listing: body read"));
    let mut out: Option<osis_crdt::Fragment> = None;
    let mut over = false;
    crate::apply::each_held_piece(tx, c, ai, &mut |_, f| {
        if over {
            return Ok(());
        }
        match &mut out {
            Some(o) => {
                o.join(f);
            }
            None => out = Some(f),
        }
        over = out.as_ref().is_some_and(|o| o.approx_bytes() > budget);
        Ok(())
    })?;
    Ok(match out {
        _ if over => PartBody::TooLarge,
        Some(f) => PartBody::Held(f.read_written()),
        None => PartBody::NotFetched,
    })
}

/// The content commit `h` reverts.
fn undoes(h: &Header) -> Option<CommitId> {
    h.undoes.filter(|_| h.kind == Kind::Content)
}

impl Engine {
    /// Turns `Event::Commits` on for this open: a transaction changing many commits then lists them
    /// all, so it stays off until someone listens. It stays on: no count to keep right.
    pub fn watch_commits(&mut self) {
        self.core.listeners.on = true;
    }

    /// `f` says whether a commit listener is on a thing: at the end of
    /// each transaction the listing of each of their aspects it touched is judged
    /// (`listing_moved`), and a part leaving history by time alone is told
    /// (`retention::leaving`). Nothing to arm per listener: the history rows are kept whoever
    /// listens.
    pub fn listen_commits(&mut self, f: CommitListeners) {
        self.core.listeners.on = true;
        self.core.listeners.of = Some(f);
    }

    /// What is here of `c`'s part on `(tid, ak)`, listed or not; `None` when it has none.
    pub fn part(&mut self, tid: &Tid, ak: &Ak, c: &CommitId, budget: usize) -> Result<Option<PartRow>> {
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(None) };
        let Some(ai) = m.aspect(tid, ak) else { return Ok(None) };
        let valid = m.valid_at(ai);
        let (c, tid, ak) = (*c, *tid, ak.clone());
        self.read(|tx| Ok(Some(PartRow { tid, ak, valid, body: part_body(tx, &c, ai, budget)?, version: None })))
    }

    /// What is here of each commit's part on `(tid, ak)`, listed or not: at most `limit` from
    /// `from`, stopping early past `budget` bytes of bodies, and whether more lie that way. The
    /// engine's own view of what it holds, under the listing rule.
    pub fn held_parts(&mut self, tid: &Tid, ak: &Ak, from: CommitFrom, limit: usize, budget: usize) -> Result<(Vec<HeldPart>, bool)> {
        let mut places = self.held_places(&[(*tid, ak.clone())], from, limit.saturating_add(1));
        let mut more = places.len() > limit;
        places.truncate(limit);
        let mut out = Vec::with_capacity(places.len());
        let mut used = 0usize;
        for (n, p) in places.iter().enumerate() {
            if used > budget {
                more = more || n < places.len();
                break;
            }
            if let Some(h) = self.held_part(tid, ak, &p.id, budget)? {
                used = used.saturating_add(match &h.body {
                    PartBody::Held(Some(v)) => osis_base::cbor::encoded_len(v),
                    PartBody::TooLarge => usize::MAX,
                    _ => 0,
                });
                out.push(h);
            }
        }
        Ok((out, more))
    }

    /// `held_parts` of one commit; `None` when it has no part there.
    pub fn held_part(&mut self, tid: &Tid, ak: &Ak, c: &CommitId, budget: usize) -> Result<Option<HeldPart>> {
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(None) };
        let purge_author = m.view.purge_author;
        let ts = m.view.ts;
        Ok(self.part(tid, ak, c, budget)?.map(|p| HeldPart { id: *c, purge_author, ts, valid: p.valid, body: p.body }))
    }

    /// Whether `c` has a listed part on one of `aspects`.
    pub fn listed_at(&mut self, c: &CommitId, aspects: &[(Tid, Ak)]) -> Result<bool> {
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(false) };
        let on: Vec<usize> = aspects.iter().filter_map(|(t, a)| m.aspect(t, a)).collect();
        let c = *c;
        self.read(|tx| {
            for ai in on {
                let Some(a) = tx.core.ix.commits.get(&c).and_then(|m| m.view.aspects.get(ai)) else { continue };
                let (tid, ak) = (a.tid, a.ak.clone());
                if !super::edits::folded(tx.core, &c, &tid, &ak) && listed(tx, &c, ai)?.is_some() {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    /// Commit `c` with its listed parts on the things `shown` lets through, bodies read up to
    /// `budget` bytes each; `None` when its header is not held.
    pub fn commit_row(&mut self, c: &CommitId, shown: &dyn Fn(&mut Engine, &Tid) -> bool, budget: usize) -> Result<Option<CommitRow>> {
        self.row(c, shown, budget, None)
    }

    /// `commit_row` with its part on `(tid, ak)` read as its own write, as a list of a fire's
    /// versions shows it (`version_places`).
    pub fn version_row(&mut self, c: &CommitId, tid: &Tid, ak: &Ak, shown: &dyn Fn(&mut Engine, &Tid) -> bool, budget: usize) -> Result<Option<CommitRow>> {
        self.row(c, shown, budget, Some((*tid, ak.clone())))
    }

    fn row(&mut self, c: &CommitId, shown: &dyn Fn(&mut Engine, &Tid) -> bool, budget: usize, itself: Option<(Tid, Ak)>) -> Result<Option<CommitRow>> {
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(None) };
        // its one purge author, in the clear
        let purge_author = m.view.purge_author;
        let (kind, node, ts, received) = (m.view.kind, m.view.author, m.view.ts, m.received);
        let header = m.header.clone();
        let things: Vec<(usize, Tid, bool)> = m.view.aspects.iter().enumerate().map(|(ai, a)| (ai, a.tid, itself.as_ref().is_some_and(|(t, k)| *t == a.tid && *k == a.ak))).collect();
        let on: Vec<(usize, bool)> = things.into_iter().filter(|(_, t, _)| shown(self, t)).map(|(ai, _, own)| (ai, own)).collect();
        let c = *c;
        let parts = self.read(|tx| {
            let mut parts = Vec::new();
            for (ai, own) in on {
                if let Some(p) = listed_part(tx, &c, ai, budget, own)? {
                    parts.push(p);
                }
            }
            Ok(parts)
        })?;
        Ok(Some(CommitRow { id: c, kind, undoes: undoes(&header), purge_author, node, ts, received, parts }))
    }

    /// Up to `n` places a listing walks on `aspects` past `from` in its direction, each once, in
    /// order: on a durable signal the honored versions' are not among them (`Indexes::originals`).
    pub fn places(&self, aspects: &[(Tid, Ak)], from: CommitFrom, n: usize) -> Vec<CommitPos> {
        self.places_in(aspects, from, n, &|k| if super::edits::durable_signal(&k.1) { self.core.ix.originals.get(k) } else { self.core.ix.by_aspect.get(k) })
    }

    /// `places` among every held commit on `aspects`, honored versions included.
    fn held_places(&self, aspects: &[(Tid, Ak)], from: CommitFrom, n: usize) -> Vec<CommitPos> {
        self.places_in(aspects, from, n, &|k| self.core.ix.by_aspect.get(k))
    }

    fn places_in<'a>(&'a self, aspects: &[(Tid, Ak)], from: CommitFrom, n: usize, of: &PlacesOf<'a>) -> Vec<CommitPos> {
        let mut all: BTreeSet<(Ts, CommitId)> = BTreeSet::new();
        for k in aspects {
            let Some(set) = of(k) else { continue };
            let it: Box<dyn Iterator<Item = &(Ts, CommitId)>> = match from {
                CommitFrom::Newest => Box::new(set.iter().rev()),
                CommitFrom::Oldest => Box::new(set.iter()),
                CommitFrom::Before(p) => Box::new(set.range(..(p.ts, p.id)).rev()),
                CommitFrom::After(p) => Box::new(set.range((Excluded((p.ts, p.id)), Unbounded))),
            };
            all.extend(it.take(n).copied());
        }
        let pos = |x: &(Ts, CommitId)| CommitPos { ts: x.0, id: x.1 };
        if from.newer() { all.iter().take(n).map(pos).collect() } else { all.iter().rev().take(n).map(pos).collect() }
    }

    /// The aspects a revert of held commit `c` may touch: those `c` touches. Signals left out: a
    /// revert writes nothing for one.
    pub fn revert_reach(&self, c: &CommitId) -> BTreeSet<(Tid, Ak)> {
        let Some(m) = self.core.ix.commits.get(c) else { return BTreeSet::new() };
        m.view.aspects.iter().filter(|a| !a.ak.signal()).map(|a| (a.tid, a.ak.clone())).collect()
    }

    /// The held commits reverting `c` (among the commits on `revert_reach` stamped after it),
    /// oldest first. A commit touching only signals has none: a revert of it writes nothing.
    pub fn reverters(&self, c: &CommitId) -> Vec<CommitId> {
        let Some(m) = self.core.ix.commits.get(c) else { return Vec::new() };
        let at = (m.view.ts, *c);
        let mut out: BTreeSet<(Ts, CommitId)> = BTreeSet::new();
        for k in self.revert_reach(c) {
            let Some(set) = self.core.ix.by_aspect.get(&k) else { continue };
            for x in set.range((Excluded(at), Unbounded)) {
                if !out.contains(x) && self.core.ix.commits.get(&x.1).is_some_and(|m| undoes(&m.header) == Some(*c)) {
                    out.insert(*x);
                }
            }
        }
        out.into_iter().map(|x| x.1).collect()
    }
}
