//! The stored placement of paged sequences (spec/crdt.md §6).
//!
//! A paged sequence keeps its placement (`osis_crdt::SeqPlace`: every node in order, hidden ones
//! included, with its depth, parent and grant, in blocks with their visible counts and least
//! depths, and a dot → block map in chunks by dot) in the aspect's placement table
//! (its rows: `rows`).
//! A session reads the top and chunk list once, then the blocks and chunks an operation misses
//! (`SeqPlace::from_top`, `fill`): a join follows the placement attached to the sequence held in
//! part (`ensure_touch` loads what a dry run of it misses first), an op by index resolves through
//! it (`attach_ops`, `absorb`), a read by index reads its blocks (`seq_range`); `write_touched`
//! writes what the join changed (`SeqPlace::diff`). A join or write it cannot follow (a reset, a
//! strip, a rebuild fallback, a miss) removes the top (`invalidate_placement`), and the
//! transaction laying it out anew at its end from the whole sequence (`unplaced`,
//! `rebuild_placement`); a read by index finding none or a damaged one reads the sequence whole
//! (`Ranged::Damaged`) and leaves the layout to the next transaction writing the state. So it is
//! exact whenever present, and a read never writes. Rebuildable: the unit tag names its
//! rules.

mod rows;

use super::*;
use rows::{block_row, chunk_row, chunks_row, parse_block, parse_chunk, parse_top, stretch_rows, top_row};
use osis_crdt::{PlaceDiff, PlaceMisses};
use std::ops::Range as Span;

/// A paged sequence's stored placement, as far as this session knows it.
#[derive(Clone, Debug, Default)]
pub(super) enum Place {
    /// Not read yet.
    #[default]
    Unread,
    /// Missing, damaged or removed: a read by index lays it out anew.
    Missing,
    /// As stored, loaded in part.
    Held(SeqPlace),
}

/// A placement row key: kind 0 the top, 1 a block, 2 the chunk list, 3 a chunk, 4 a stretch
/// (next to the top: an edit writes both).
fn place_key(set: &PageSet, kind: u8, id: u64) -> Vec<u8> {
    let mut k = set.prefix();
    k.push(if kind == 4 { 0 } else { kind });
    if matches!(kind, 1 | 4) {
        k.extend_from_slice(&id.to_be_bytes());
    }
    k
}

/// The key of the dot-map chunk starting at `lo` (`None`: the first).
fn chunk_key(set: &PageSet, lo: Option<&Dot>) -> Vec<u8> {
    let mut k = place_key(set, 3, 0);
    match lo {
        None => k.push(0),
        Some(d) => {
            k.push(1);
            dot_key(d, &mut k);
        }
    }
    k
}

fn put_place(txn: &mut Transaction<'_>, pt: Table, key: Vec<u8>, block: bool, row: Vec<u8>) -> Result<()> {
    // counted: scale tests read the number of placement rows written
    let _s = osis_base::costs::span(if block { "placement block write" } else { "placement row write" });
    txn.table_put(pt, &key, row, Shred::No)?;
    Ok(())
}

/// The stored placement of the paged sequence `set`, read once per session (`None`: missing or
/// damaged).
pub(super) fn held(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet) -> Result<Option<SeqPlace>> {
    match &set.place {
        Place::Held(p) => return Ok(Some(p.clone())),
        Place::Missing => return Ok(None),
        Place::Unread => {}
    }
    let _s = osis_base::costs::span("placement open");
    let mut p = None;
    set.stretches.clear();
    if let Some(pt) = txn.table(tid, ak, PLACE_TABLE)?
        && let (Some(top), Some(chunks)) = (txn.table_get(pt, &place_key(set, 0, 0))?, txn.table_get(pt, &place_key(set, 2, 0))?)
    {
        let (start, end) = (place_key(set, 4, 0), [set.prefix(), vec![1]].concat());
        let mut stretches = BTreeMap::new();
        let mut ok = true;
        scan_table(txn, pt, &start, Some(&end), |k, v| {
            match k.get(start.len() - 8..).and_then(|x| <[u8; 8]>::try_from(x).ok()) {
                Some(id) => {
                    stretches.insert(u64::from_be_bytes(id), v);
                }
                None => ok = false,
            }
            Ok(())
        })?;
        p = ok.then(|| parse_top(&top, &stretches, &chunks)).flatten().and_then(|t| SeqPlace::from_top(&t));
        if p.is_some() {
            set.stretches = stretches;
        }
    }
    set.place = p.clone().map_or(Place::Missing, Place::Held);
    Ok(p)
}

/// Loads into `p` the blocks and chunks `m` names; `false` if a row is missing or damaged.
fn fill_place(txn: &mut Transaction<'_>, pt: Table, set: &PageSet, p: &mut SeqPlace, blocks: &[usize], chunks: &[Option<Dot>]) -> Result<bool> {
    for b in blocks {
        let _s = osis_base::costs::span("placement block load");
        let Some(rows) = txn.table_get(pt, &place_key(set, 1, *b as u64))?.as_deref().and_then(parse_block) else { return Ok(false) };
        if !p.fill(*b, rows) {
            return Ok(false);
        }
    }
    for c in chunks {
        let Some(e) = txn.table_get(pt, &chunk_key(set, c.as_ref()))?.as_deref().and_then(parse_chunk) else { return Ok(false) };
        if !p.fill_chunk(c.as_ref(), e) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The dot ranges of `set`'s loaded pages.
fn cover_of(set: &PageSet) -> Vec<(Option<Dot>, Option<Dot>)> {
    set.loaded.values().cloned().collect()
}

/// Notes `p` as `set`'s stored placement and attaches it.
fn hold(f: &mut Fragment, set: &mut PageSet, p: SeqPlace) {
    set.place = Place::Held(p.clone());
    attach(f, set, Some(p));
}

/// Attaches `p` to the sequence of `set` in `f`, its cover the pages loaded.
pub(super) fn attach(f: &mut Fragment, set: &PageSet, p: Option<SeqPlace>) {
    if let Some(p) = &p {
        p.cover(cover_of(set));
    }
    if let Some(s) = f.at_steps_mut(&set.path) {
        s.set_seq_place(p);
    }
}

/// Loads what `p` missed (blocks, chunks, the pages of records); `Ok(false)`: give up (a row
/// damaged, or every record looked at).
#[allow(clippy::too_many_arguments)]
fn absorb_into(txn: &mut Transaction<'_>, t: Table, pt: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, p: &mut SeqPlace, m: &PlaceMisses) -> Result<bool> {
    if m.all || !fill_place(txn, pt, set, p, &m.blocks, &m.chunks)? {
        return Ok(false);
    }
    for (a, b) in &m.recs {
        ensure_span(txn, t, set, bound, f, a, b)?;
    }
    Ok(true)
}

/// Writes the placement `cur` of `set`: what changed against `old` (the placement as stored,
/// which `cur` descends from), else all of it (`cur` loaded whole). `false`: neither fits.
pub(super) fn write_place(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, cur: &SeqPlace, old: Option<&SeqPlace>, shred: Shred) -> Result<bool> {
    let _s = osis_base::costs::span("placement write");
    let top = cur.top();
    let pt = txn.create_table(tid, ak, PLACE_TABLE)?;
    let d = match old.and_then(|o| cur.diff(o)) {
        Some(d) => d,
        None if cur.is_partial() => return Ok(false),
        // all of it, over nothing
        None => {
            clear_placement(txn, pt, set, shred)?;
            set.stretches.clear();
            let chunks = std::iter::once(None).chain(top.chunks.iter().cloned().map(Some)).collect();
            PlaceDiff { blocks: top.blocks.iter().map(|b| b.id).collect(), gone: Vec::new(), chunks, dir: true }
        }
    };
    for b in &d.blocks {
        let Some(rows) = cur.rows(*b) else { return Ok(false) };
        put_place(txn, pt, place_key(set, 1, *b as u64), true, block_row(&rows))?;
    }
    for b in &d.gone {
        txn.table_remove(pt, &place_key(set, 1, *b as u64), shred)?;
    }
    for c in &d.chunks {
        let Some(e) = cur.chunk(c.as_ref()) else { return Ok(false) };
        put_place(txn, pt, chunk_key(set, c.as_ref()), false, chunk_row(&e))?;
    }
    if d.dir {
        put_place(txn, pt, place_key(set, 2, 0), false, chunks_row(&top))?;
    }
    let stretches = stretch_rows(&top);
    for (k, g) in &stretches {
        if set.stretches.get(k) != Some(g) {
            put_place(txn, pt, place_key(set, 4, *k), false, g.clone())?;
        }
    }
    let kept: BTreeSet<u64> = stretches.iter().map(|g| g.0).collect();
    for k in set.stretches.keys().filter(|k| !kept.contains(k)) {
        txn.table_remove(pt, &place_key(set, 4, *k), shred)?;
    }
    put_place(txn, pt, place_key(set, 0, 0), false, top_row(&top, &stretches))?;
    set.stretches = stretches.into_iter().collect();
    set.place = Place::Held(cur.clone());
    Ok(true)
}

/// Lays out the placement of the paged sequence `set` (`c`, loaded whole) anew; the sequence
/// keeps it cached, so the session's joins follow it.
pub(super) fn write_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, c: &Fragment, shred: Shred) -> Result<()> {
    if !set.whole {
        return Err(Error::Corrupt("state sequence not loaded"));
    }
    let p = c.seq_place().ok_or(Error::Corrupt("state sequence"))?;
    if !write_place(txn, tid, ak, set, &p, None, shred)? {
        return Err(Error::Corrupt("state sequence placement"));
    }
    Ok(())
}

/// Invalidates the stored placement of the paged sequence `set` (a write changed it in a way
/// not followed): removes its top; the writing transaction lays it out anew at its end
/// (`unplaced`, `rebuild_placement`). The other rows stay until then.
pub(super) fn invalidate_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, shred: Shred) -> Result<()> {
    set.relay = true;
    if matches!(set.place, Place::Missing) {
        return Ok(());
    }
    if let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? {
        txn.table_remove(pt, &place_key(set, 0, 0), shred)?;
    }
    set.place = Place::Missing;
    set.stretches.clear();
    Ok(())
}

/// Drops every placement row of `set`.
fn clear_placement(txn: &mut Transaction<'_>, pt: Table, set: &PageSet, shred: Shred) -> Result<()> {
    clear_table(txn, pt, &set.prefix(), &set.end(), shred)
}

/// Once every page of the paged sequence `set` is loaded: its placement as stored, loaded whole
/// (its text's chars set), is the sequence's cached one, so a whole session's joins and ops
/// follow it and its writes keep it; none (missing or damaged) leaves the sequence to a whole
/// pass.
pub(super) fn place_whole(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, f: &mut Fragment) -> Result<()> {
    let _s = osis_base::costs::span("placement whole");
    let at = set.path.clone();
    let held = if set.pending { None } else { held(txn, tid, ak, set)? };
    let Some(mut p) = held else {
        // a whole pass of the records as they are (the next write writes it whole)
        attach(f, set, None);
        return Ok(());
    };
    let (bs, cs) = p.stubs();
    let ok = match txn.table(tid, ak, PLACE_TABLE)? {
        Some(pt) => fill_place(txn, pt, set, &mut p, &bs, &cs)?,
        None => false,
    };
    if !ok || !p.complete() {
        attach(f, set, None);
        set.lose_place();
        return Ok(());
    }
    if let Some(s) = f.at_steps(&at) {
        s.fill_chars(&mut p);
    }
    hold(f, set, p);
    Ok(())
}

/// Prepares the ops `ops` on paged sequences (by index, an edit, anything inside an element at
/// an index) to run on the pages loaded: loads the pages along their paths and attaches each
/// sequence's stored placement; the caller runs them and loads what they missed (`absorb`)
/// until nothing is. `false`: not that kind (another op, a sequence not paged, loaded whole or
/// without a placement): load whole.
pub(crate) fn attach_ops(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, ops: &[osis_crdt::PathOp]) -> Result<bool> {
    use osis_crdt::Op;
    let t = table(txn, tid, ak)?;
    for op in ops {
        // ops by index; an edit (resolved around its change when the read there matches its
        // base); anything inside an element at an index (never paged apart from its sequence)
        let k = op.path.iter().position(|s| matches!(s, PathSeg::Index(_)));
        if k.is_none() && !matches!(&op.op, Op::Insert { .. } | Op::Delete { .. } | Op::Move { .. } | Op::Edit { new: Value::Str(_) | Value::List(_), .. }) {
            return Ok(false);
        }
        let at = walk(txn, tid, ak, t, idx, f, op.path.get(..k.unwrap_or(op.path.len())).unwrap_or_default())?;
        let [p] = at.as_slice() else { return Ok(false) };
        let Some(set) = idx.sets.get_mut(p).filter(|s| is_seq(s) && !s.whole) else { return Ok(false) };
        if let Some(PathSeg::Index(i)) = k.and_then(|k| op.path.get(k)) {
            // the element loaded up front: a large value's lookup (`chunk_ops`) finds it held
            if !step_index(txn, tid, ak, t, set, &mut idx.bound, f, p, *i..i.saturating_add(1))? {
                return Ok(false);
            }
            continue;
        }
        let Some(pl) = held(txn, tid, ak, set)? else { return Ok(false) };
        // the skeleton holds no sequence without a reset or `W`: its first page restores it
        if f.at_steps(p).is_none() {
            ensure_present(txn, t, set, &mut idx.bound, f)?;
        }
        attach(f, set, Some(pl));
    }
    Ok(true)
}

/// The work bound of paged runs (notes/engine-paged.md): their work, the latest's apart. Runs
/// go on while those before the latest stay within `budget`, so all of them cost at most
/// `budget` plus two runs (the one passing it and the latest), each at most the run on the whole
/// state.
#[derive(Default)]
pub struct Runs {
    before: usize,
    latest: usize,
}

impl Runs {
    /// Charges a new run `work`; the latest so far joins those before.
    fn next(&mut self, work: usize) {
        self.before += std::mem::replace(&mut self.latest, work);
    }

    /// Whether the runs before the latest passed `budget` (go whole).
    fn past(&self, budget: usize) -> bool {
        self.before > budget
    }
}

/// Loads what the placements attached to the paged sequences missed since the last call,
/// charging the run's work to `runs` (its follows' and plans', at least one per sequence that
/// missed).
/// `Some(true)`: something was (run again), `Some(false)`: nothing, `None`: give up (load whole):
/// the runs so far looked at every record, or the runs before this one passed about one whole
/// pass of the paged sequences in work (a run stops at its first miss, so ops touching many
/// places take as many runs; a count of runs is no bound). The latest run's work is not
/// counted: going whole runs the op again, at about that cost, after a whole pass.
pub fn absorb(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, runs: &mut Runs) -> Result<Option<bool>> {
    let t = table(txn, tid, ak)?;
    let mut any = false;
    let budget: usize = idx.sets.values().filter(|s| is_seq(s) && !s.whole).filter_map(|s| s.stored().map(|p| p.len().max(1024))).sum();
    runs.next(0);
    for set in idx.sets.values_mut().filter(|s| is_seq(s) && !s.whole) {
        let Some(mut p) = set.stored().cloned() else { continue };
        let m = p.misses();
        if !m.any() {
            continue;
        }
        any = true;
        runs.latest += m.work.max(1);
        if runs.past(budget) {
            let _s = osis_base::costs::span("paged op whole: runs");
            return Ok(None);
        }
        if m.all {
            // counted: how often an op on the pages loaded gives up and loads whole
            let _s = osis_base::costs::span(if m.whole { "paged op whole: whole pass" } else { "paged op whole: every record" });
            return Ok(None);
        }
        let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(None) };
        if !absorb_into(txn, t, pt, set, &mut idx.bound, f, &mut p, &m)? {
            return Ok(None);
        }
        hold(f, set, p);
    }
    Ok(Some(any))
}

/// What a read of a paged sequence's elements by index found (`seq_range`).
pub enum Ranged {
    /// The sequence's path; the elements' dots, in order, with the pages holding them loaded;
    /// the sequence's visible length.
    Read(Vec<Step>, Vec<Dot>, usize),
    /// The path does not lead to one paged sequence (read as usual).
    Unpaged,
    /// The sequence's placement is missing or damaged: read whole (the next transaction writing
    /// the state lays it out anew, `PageSet::relay`).
    Damaged,
}

/// The visible elements `r` (by index, clamped) of the paged sequence at `path` (op path
/// segments) through its placement: the top, the blocks holding them and the pages holding
/// their records, nothing else of the sequence.
pub fn seq_range(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, path: &[PathSeg], r: Span<usize>) -> Result<Ranged> {
    let t = table(txn, tid, ak)?;
    let at = walk(txn, tid, ak, t, idx, f, path)?;
    let [p] = at.as_slice() else { return Ok(Ranged::Unpaged) };
    let Some(set) = idx.sets.get_mut(p).filter(|s| is_seq(s)) else { return Ok(Ranged::Unpaged) };
    let Some(pl) = held(txn, tid, ak, set)? else { return Ok(Ranged::Damaged) };
    let total = pl.shown();
    match load_range(txn, tid, ak, t, set, &mut idx.bound, f, pl, r)? {
        Some(dots) => Ok(Ranged::Read(p.clone(), dots, total)),
        None => Ok(Ranged::Damaged),
    }
}

/// The visible elements `r` (by index, clamped) of the paged sequence `set` through its stored
/// placement `pl`: loads the blocks holding them and the pages holding their records; `None`
/// if a row is missing or damaged (then the placement is noted missing).
#[allow(clippy::too_many_arguments)]
fn load_range(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, pl: SeqPlace, r: Span<usize>) -> Result<Option<Vec<Dot>>> {
    let Some(dots) = load_rows(txn, tid, ak, set, pl, r)? else { return Ok(None) };
    for d in &dots {
        ensure_dot(txn, t, set, bound, f, d)?;
    }
    Ok(Some(dots))
}

/// `load_range`'s rows only: the blocks holding the visible elements `r`, their dots in order.
fn load_rows(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, mut pl: SeqPlace, r: Span<usize>) -> Result<Option<Vec<Dot>>> {
    let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(None) };
    let total = pl.shown();
    // a reversed range is empty
    let lo = r.start.min(total);
    let hi = r.end.min(total).max(lo);
    pl.visible(lo..hi);
    let m = pl.misses();
    let whole = !m.any() || fill_place(txn, pt, set, &mut pl, &m.blocks, &m.chunks)?;
    let dots = pl.visible(lo..hi);
    if !whole || pl.misses().any() || dots.len() != hi - lo {
        set.lose_place();
        return Ok(None);
    }
    set.place = Place::Held(pl);
    Ok(Some(dots))
}

/// For a step at an index into the paged sequence `set`: loads the block and page holding the
/// visible element there (`r`) through the stored placement and attaches it, so what reads or
/// writes inside the element resolves on the pages loaded. `false`: no placement (load the sequence
/// whole).
#[allow(clippy::too_many_arguments)]
pub(super) fn step_index(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, p: &[Step], r: Span<usize>) -> Result<bool> {
    let Some(pl) = held(txn, tid, ak, set)? else { return Ok(false) };
    if load_range(txn, tid, ak, t, set, bound, f, pl, r)?.is_none() {
        return Ok(false);
    }
    if f.at_steps(p).is_none() {
        ensure_present(txn, t, set, bound, f)?;
    }
    let Some(pl) = set.stored().cloned() else { return Ok(false) };
    attach(f, set, Some(pl));
    Ok(true)
}

/// The paged sequences whose placement is to be laid out anew (`PageSet::relay`).
pub fn unplaced(idx: &StatePages) -> Vec<Vec<Step>> {
    idx.sets.iter().filter(|(_, s)| s.relay).map(|(p, _)| p.clone()).collect()
}

/// Lays the placement of the paged sequence at `p` out anew, its pages loaded whole (none for a
/// sequence no longer in the state: a removed entry's).
pub fn rebuild_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, p: &[Step]) -> Result<()> {
    let t = table(txn, tid, ak)?;
    let Some(set) = idx.sets.get_mut(p) else { return Ok(()) };
    ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
    set.relay = false;
    match f.at_steps(p) {
        Some(c @ Fragment::Seq(_)) => write_placement(txn, tid, ak, set, c, Shred::No),
        _ => Ok(()),
    }
}

/// Loads what following the join of `d` into the paged sequence `set` needs into its stored
/// placement and the pages, and attaches the placement (none if missing).
#[allow(clippy::too_many_arguments)]
pub(super) fn prefetch(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, t: Table, set: &mut PageSet, bound: &mut Bound, f: &mut Fragment, d: &Fragment) -> Result<()> {
    let Some(mut pl) = held(txn, tid, ak, set)? else { return Ok(()) };
    let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(()) };
    let _s = osis_base::costs::span("placement prefetch");
    let at = set.path.clone();
    // a dry run stops at its first miss, so a delta touching many places takes as many runs;
    // each costs its plans and follow work, the runs before the latest about one whole pass's at
    // most (the join repeats the latest's), then the join drops the placement (laid out anew, a
    // whole pass)
    let budget = pl.len().max(1024);
    let mut runs = Runs::default();
    loop {
        pl.cover(cover_of(set));
        let Some(s) = f.at_steps(&at) else { break };
        s.dry_follow(d, &pl);
        let m = pl.misses();
        runs.next(m.work);
        if !m.any() || runs.past(budget) {
            break;
        }
        if !absorb_into(txn, t, pt, set, bound, f, &mut pl, &m)? {
            break;
        }
    }
    hold(f, set, pl);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // notes/engine-paged.md, The work bound: however a hostile delta
    // spreads its runs' work (many cheap runs, many just under the budget, one dearer than it,
    // rising), the runs go whole after at most the budget plus two runs; one dear run runs again.
    #[test]
    fn runs_bound_total_work() {
        let budget = 1_000;
        let total = |ws: &mut dyn Iterator<Item = usize>| {
            let (mut runs, mut max) = (Runs::default(), 0);
            for w in ws.take(10 * budget) {
                runs.next(w);
                max = max.max(w);
                if runs.past(budget) {
                    break;
                }
            }
            (runs.before + runs.latest, max)
        };
        let shapes: [&mut dyn Iterator<Item = usize>; 5] = [&mut std::iter::repeat(1), &mut std::iter::repeat(budget - 1), &mut std::iter::repeat(budget), &mut (1..).map(|k| k * k), &mut std::iter::once(100 * budget).chain(std::iter::repeat(budget / 2))];
        for ws in shapes {
            let (t, max) = total(ws);
            assert!(t <= budget + 2 * max, "{t} past {budget} + 2 * {max}");
        }
        let (t, _) = total(&mut [5 * budget, 1].into_iter());
        assert_eq!(t, 5 * budget + 1, "a dear run runs again");
    }
}
