//! The stored placement of paged sequences (spec/crdt.md §6).
//!
//! A paged sequence keeps its placement (`osis_crdt::SeqPlace`: every node in order, hidden ones
//! included, with its depth, parent and grant, in blocks with their visible counts and least
//! depths, and a dot → block map in chunks by dot) in the aspect's placement table
//! (its rows: `rows`).
//! A session reads the top and chunk list once, then the blocks and chunks an operation misses
//! (`SeqPlace::from_top`, `fill`, `placed`): a join follows the placement attached to the sequence held in
//! part (`follow` loads what a dry run of it misses first), an op or a read by index resolves through it; `write_changed`
//! writes what the join changed (`SeqPlace::diff`). A join or write it cannot follow (a reset, a
//! strip, a rebuild fallback, a miss) removes the top (`invalidate_placement`), and the
//! transaction laying it out anew at its end from the whole sequence (`unplaced`,
//! `rebuild_placement`); a read by index finding none or a damaged one reads the sequence whole
//! and leaves the layout to the next transaction writing the state. So it is
//! exact whenever present, and a read never writes. Rebuildable: the unit tag names its
//! rules.

mod rows;

use super::*;
use rows::{block_row, chunk_row, chunks_row, parse_block, parse_chunk, parse_top, stretch_rows, top_row};
use osis_crdt::PlaceDiff;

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
        p = ok.then(|| parse_top(&top, &stretches, &chunks)).flatten().and_then(|t| SeqPlace::from_top(&t, set.id));
        if p.is_some() {
            set.stretches = stretches;
        }
    }
    set.place = p.clone().map_or(Place::Missing, Place::Held);
    Ok(p)
}

/// Loads into `p` the blocks and chunks `m` names; `false` if a row is missing or damaged.
fn fill_place<'a>(txn: &mut Transaction<'_>, pt: Table, set: &PageSet, p: &mut SeqPlace, blocks: impl IntoIterator<Item = usize>, chunks: impl IntoIterator<Item = &'a Option<Dot>>) -> Result<bool> {
    for b in blocks {
        let _s = osis_base::costs::span("placement block load");
        let Some(rows) = txn.table_get(pt, &place_key(set, 1, b as u64))?.as_deref().and_then(parse_block) else { return Ok(false) };
        if !p.fill(b, rows) {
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

/// Notes `p` as `set`'s stored placement and attaches it.
fn hold(f: &mut Fragment, set: &mut PageSet, p: SeqPlace) {
    set.place = Place::Held(p.clone());
    attach(f, set, Some(p));
}

/// Attaches `p` to the sequence of `set` in `f` (`None`: none).
pub(super) fn attach(f: &mut Fragment, set: &PageSet, p: Option<SeqPlace>) {
    if let Some(s) = f.at_steps_mut(&set.path) {
        s.set_seq_place(p);
    }
}

/// Attaches the stored placement of `set` where `m` missed it, and loads the rows of it that `m` names. `false`: every record
/// is needed instead (none is stored, or a row is damaged).
pub(super) fn placed(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &mut PageSet, f: &mut Fragment, m: &Missed) -> Result<bool> {
    if !m.place && m.blocks.is_empty() && m.chunks.is_empty() {
        return Ok(true);
    }
    let Some(mut p) = held(txn, tid, ak, set)? else { return Ok(false) };
    let Some(pt) = txn.table(tid, ak, PLACE_TABLE)? else { return Ok(false) };
    if !fill_place(txn, pt, set, &mut p, m.blocks.iter().copied(), &m.chunks)? {
        set.lose_place();
        attach(f, set, None);
        return Ok(false);
    }
    hold(f, set, p);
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
    if !c.held_whole(&[]) {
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
    // (changed since it was written, it may not be the records' any more)
    let held = if f.changed_at(&at, set.enc).is_none_or(|d| !d.is_empty()) { None } else { held(txn, tid, ak, set)? };
    let Some(mut p) = held else {
        // a whole pass of the records as they are (the next write writes it whole)
        attach(f, set, None);
        return Ok(());
    };
    let (bs, cs) = p.stubs();
    let ok = match txn.table(tid, ak, PLACE_TABLE)? {
        Some(pt) => fill_place(txn, pt, set, &mut p, bs, &cs)?,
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

/// Debug: how many rows the placement of `set` has stored, and how many it names (none: none is stored).
#[cfg(debug_assertions)]
pub(super) fn rows_kept(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &PageSet) -> Result<(usize, usize)> {
    let (Some(top), Some(t)) = (set.stored().map(SeqPlace::top), txn.table(tid, ak, PLACE_TABLE)?) else { return Ok((0, 0)) };
    let mut n = 0;
    scan_table(txn, t, &set.prefix(), Some(&set.end()), |_, _| {
        n += 1;
        Ok(())
    })?;
    // the top, the chunk list and the first chunk; then the others, the stretches and the blocks
    Ok((n, 3 + top.chunks.len() + set.stretches.len() + top.blocks.len()))
}

/// The work bound of paged runs (notes/engine-paged.md): their work, the latest's apart. Runs
/// go on while those before the latest stay within `budget`, so all of them cost at most
/// `budget` plus two runs (the one passing it and the latest), each at most the run on the whole
/// state.
#[derive(Default)]
pub(super) struct Runs {
    before: usize,
    latest: usize,
}

impl Runs {
    /// Charges a new run `work`; the latest so far joins those before.
    pub(super) fn next(&mut self, work: usize) {
        self.before += std::mem::replace(&mut self.latest, work);
    }

    /// Whether the runs before the latest passed `budget` (go whole).
    pub(super) fn past(&self, budget: usize) -> bool {
        self.before > budget
    }
}

/// The paged sequences whose placement is to be laid out anew (`PageSet::relay`).
pub fn unplaced(idx: &StatePages) -> Vec<Vec<Step>> {
    idx.sets.iter().filter(|(_, s)| s.relay).map(|(p, _)| p.clone()).collect()
}

/// Lays the placement of the paged sequence at `p` out anew, its pages loaded whole (none for a
/// sequence no longer in the state: a removed entry's).
pub fn rebuild_placement(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &mut Fragment, p: &[Step]) -> Result<()> {
    let t = table(txn, tid, ak)?;
    if f.at_steps(p).is_none() {
        // (the page of what holds it may not be loaded)
        load_all(txn, tid, ak, idx, f)?;
    }
    let Some(set) = idx.sets.get_mut(p) else { return Ok(()) };
    ensure_set(txn, tid, ak, t, set, &mut idx.bound, f)?;
    set.relay = false;
    match f.at_steps(p) {
        Some(c @ Fragment::Seq(_)) => write_placement(txn, tid, ak, set, c, Shred::No),
        _ => Ok(()),
    }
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
