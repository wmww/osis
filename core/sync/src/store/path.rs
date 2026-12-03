//! Paths per kept unit (spec/sync-store.md §2 The head of a unit, §3, §5 Path): the steps from a
//! root to the head this store serves, the path the `sync.0` of S's head (its thing's
//! independent) records here, at a reader and a node keeping S unread alike
//! (`Store::serve_path`), with that head's tid. A head move logs a head event. A thing unit
//! carries no stamp, so no path.

use super::entries::add_usage;
use osis_engine::sync::Unit;
use osis_base::Tid;
use super::rows::{self, R, W};
use super::Env;
use crate::types::Result;
use osis_engine::sync::Path;
use osis_blob::{Step, StepId};
use osis_store::{Shred, Transaction};
use std::collections::BTreeMap;
use std::sync::Arc;

pub(crate) fn len(t: &mut Transaction<'_>, s: &Unit) -> Result<u32> {
    Ok(head_row(t, s)?.map_or(0, |(n, _)| n))
}

/// S's `H/` row: its path's length and its head thing.
fn head_row(t: &mut Transaction<'_>, s: &Unit) -> Result<Option<(u32, Tid)>> {
    let Some(v) = t.get_local(&rows::head_key(s))? else { return Ok(None) };
    let mut r = R::new(&v);
    let n = r.u32()?;
    let h = Tid::from_bytes(r.array()?);
    r.end()?;
    Ok(Some((n, h)))
}

/// Step `i` of S's path as its row holds it: its bytes.
pub(crate) fn step_row(t: &mut Transaction<'_>, s: &Unit, i: u32) -> Result<Option<Vec<u8>>> {
    Ok(t.get_local(&rows::step_key(s, i))?)
}

/// S's path as its rows hold it, parsed: its steps, and each step's ID.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    pub path: Arc<Path>,
    pub ids: Vec<StepId>,
    /// The independent thing whose path it is.
    pub head_thing: Tid,
}

impl Kept {
    pub(crate) fn head(&self) -> Option<(u32, &Step)> {
        let i = self.path.steps.len().checked_sub(1)?;
        Some((i as u32, self.path.steps.get(i)?))
    }
}

/// The durable part's paths parsed (`Kept`), per unit: parsed at the first read, then changed
/// by the writes that change the rows (`append`, `truncate`), staged in the
/// transaction and taken at its commit (`end`). A read of one reads its stamp in `Memory::stamps`,
/// which a committed change moves. The memory part holds no path.
#[derive(Clone, Default)]
pub(crate) struct Paths {
    kept: BTreeMap<Unit, Arc<Kept>>,
    /// This transaction's changes: `None`, no path.
    staged: BTreeMap<Unit, Option<Arc<Kept>>>,
}

/// The stamp key of S's path in `Memory::stamps`.
#[derive(Hash)]
struct PathOf<'a>(&'static str, &'a Unit);

impl Paths {
    /// Whether this transaction changed a path.
    pub(crate) fn staged(&self) -> bool {
        !self.staged.is_empty()
    }

    /// The transaction ends, committed or not.
    pub(crate) fn end(&mut self, committed: bool, stamps: &osis_base::memo::Stamps) {
        for (s, k) in std::mem::take(&mut self.staged) {
            if !committed {
                continue;
            }
            stamps.wrote(&PathOf("path", &s), true);
            match k {
                Some(k) => self.kept.insert(s, k),
                None => self.kept.remove(&s),
            };
        }
    }
}

/// S's path, parsed once per change (`Paths`). O(1) once parsed.
pub(crate) fn kept(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<Option<Arc<Kept>>> {
    if t.is_memory() {
        return Ok(None);
    }
    env.mem.stamps.read(&PathOf("path", s));
    if let Some(k) = env.paths.staged.get(s) {
        return Ok(k.clone());
    }
    if let Some(k) = env.paths.kept.get(s) {
        return Ok(Some(k.clone()));
    }
    let Some((n, head_thing)) = head_row(t, s)?.filter(|(n, _)| *n > 0) else { return Ok(None) };
    let (mut steps, mut ids) = (Vec::with_capacity(n as usize), Vec::with_capacity(n as usize));
    for i in 0..n {
        let Some(r) = step_row(t, s, i)? else { break };
        ids.push(StepId(osis_base::hash::hash(&r)));
        steps.push(Step::parse(&r).map_err(osis_engine::Error::from)?);
    }
    let k = Arc::new(Kept { path: Arc::new(Path { steps }), ids, head_thing });
    env.paths.kept.insert(*s, k.clone());
    Ok(Some(k))
}

/// Changes S's parsed path as its rows change in this transaction: before they do (a first read
/// parses the rows as they were).
fn change(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, f: impl FnOnce(&mut Kept)) -> Result<()> {
    debug_assert!(!t.is_memory(), "a path written in the memory part");
    let mut k = kept(t, env, s)?.unwrap_or_else(|| Arc::new(Kept { path: Arc::default(), ids: Vec::new(), head_thing: s.tid }));
    f(Arc::make_mut(&mut k));
    let k = (!k.ids.is_empty()).then_some(k);
    env.paths.staged.insert(*s, k);
    Ok(())
}

/// The head and its index.
pub(crate) fn head(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<Option<(u32, Step)>> {
    Ok(kept(t, env, s)?.and_then(|k| k.head().map(|(i, st)| (i, st.clone()))))
}

/// The head's ID.
pub(crate) fn head_id(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<Option<StepId>> {
    Ok(kept(t, env, s)?.and_then(|k| k.ids.last().copied()))
}

pub(crate) fn read(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<Option<Arc<Path>>> {
    Ok(kept(t, env, s)?.map(|k| k.path.clone()))
}

/// Bytes a step counts toward the caps.
fn step_bytes(step: &Step) -> u64 {
    step.to_bytes().len() as u64
}

/// Appends `step` (the head's child, or a root); logs the head event.
fn append(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, head_thing: &Tid, step: &Step) -> Result<()> {
    change(t, env, s, |k| {
        Arc::make_mut(&mut k.path).steps.push(step.clone());
        k.ids.push(step.id());
        k.head_thing = *head_thing;
    })?;
    let n = len(t, s)?;
    t.put_local(&rows::step_key(s, n), &step.to_bytes(), Shred::No)?;
    t.put_local(&rows::head_key(s), &W::default().u32(n + 1).raw(head_thing.as_bytes()).take(), Shred::No)?;
    let add = step_bytes(step);
    add_usage(t, env, s, |u| u.bytes = u.bytes.saturating_add(add))?;
    t.log_head(*s, &step.id().0)?;
    Ok(())
}

/// Drops S's path rows (its usage with them).
pub(crate) fn erase(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit) -> Result<()> {
    truncate(t, env, s, 0)
}

/// Drops S's path rows from index `keep` on (its usage with them).
fn truncate(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, keep: u32) -> Result<()> {
    let n = len(t, s)?;
    if keep < n {
        change(t, env, s, |k| {
            Arc::make_mut(&mut k.path).steps.truncate(keep as usize);
            k.ids.truncate(keep as usize);
        })?;
    }
    let mut freed = 0;
    for i in keep..n {
        if let Some(row) = step_row(t, s, i)? {
            freed += row.len() as u64;
        }
        t.remove_local(&rows::step_key(s, i), Shred::No)?;
    }
    if keep == 0 {
        t.remove_local(&rows::head_key(s), Shred::No)?;
    } else if keep < n
        && let Some((_, h)) = head_row(t, s)?
    {
        t.put_local(&rows::head_key(s), &W::default().u32(keep).raw(h.as_bytes()).take(), Shred::No)?;
    }
    add_usage(t, env, s, |u| u.bytes = u.bytes.saturating_sub(freed))
}

/// What `serve` did to S's path.
pub(crate) struct Served {
    /// The head moved.
    pub moved: bool,
    /// Steps from this index on left the path: the stamp verdicts naming them were dropped from
    /// the durable part's entries (`entries::unvouch_from`), the memory part's are the caller's.
    pub cut: Option<u32>,
}

/// S's served path: made what its `sync.0` records, at a reader and a node keeping S unread
/// alike (spec/sync-store.md §3), the steps it shares with the path held kept, the head event
/// logged when the head moved. A head moved over a refusal told to a record's source marks S
/// anew (`rows::ANEW_SOME`) unless a mark stands: refusals told under the old head are shown
/// again (spec/sync-streams.md §4 Refused).
pub(crate) fn serve(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, head_thing: &Tid, path: &Path) -> Result<Served> {
    let held = kept(t, env, s)?;
    let moved_head = held.as_ref().is_some_and(|k| k.head_thing != *head_thing);
    let old = held.map(|k| k.path.steps.clone()).unwrap_or_default();
    if old == path.steps && !moved_head {
        return Ok(Served { moved: false, cut: None });
    }
    // under another head thing (its independent moved) nothing of the old path stays
    let same = if moved_head { 0 } else { old.iter().zip(&path.steps).take_while(|(a, b)| a == b).count() };
    let keep = u32::try_from(same).unwrap_or(u32::MAX);
    let cut = (same < old.len()).then_some(keep);
    truncate(t, env, s, keep)?;
    if cut.is_some() {
        super::entries::unvouch_from(t, env, s, keep)?;
    }
    for st in path.steps.iter().skip(same) {
        append(t, env, s, head_thing, st)?;
    }
    // cut back to a step held: that step is the head now
    if same == path.steps.len()
        && let Some(head) = path.steps.last()
    {
        t.log_head(*s, &head.id().0)?;
    }
    let mark = rows::anew_key(s);
    if t.get_local(&mark)?.is_none() && t.records_any_row(s, rows::tag::TOLD, b"")? {
        t.put_local(&mark, rows::ANEW_SOME, Shred::No)?;
    }
    Ok(Served { moved: true, cut })
}

/// Whether `ok` holds of a step on S's path before its head: a stamp or Delete verifying under
/// such a step's keys only is under superseded keys (code 9, spec/sync-store.md §6).
pub(crate) fn earlier(t: &mut Transaction<'_>, env: &mut Env<'_>, s: &Unit, ok: impl Fn(&Step) -> bool) -> Result<bool> {
    let Some(k) = kept(t, env, s)? else { return Ok(false) };
    let n = k.path.steps.len().saturating_sub(1);
    Ok(k.path.steps.iter().take(n).rev().any(ok))
}
