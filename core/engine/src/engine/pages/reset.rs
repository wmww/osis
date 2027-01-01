//! A join that resets a paged collection, done a page at a time.

use super::*;
use crate::retention::Killed;
use osis_crdt::Changes;

/// What `join_reset` did.
pub enum Reset {
    /// It does not fit the pages: join the whole state.
    Whole,
    /// Pages rewritten: the new skeleton (no page loaded) and the unit's state field.
    Paged { skeleton: Fragment, unit: Vec<u8>, changes: Changes },
    /// The joined state, to write whole (its pages joined already): a paged collection's
    /// encoding changed, an element outgrew a page, the skeleton outgrew the unit, or nothing
    /// is left.
    Laid { state: Option<Fragment>, changes: Changes },
}

/// `g` on each page of a paged collection, in order, one held at a time.
fn each_page(txn: &mut Transaction<'_>, t: Table, set: &PageSet, mut g: impl FnMut(Fragment)) -> Result<()> {
    for key in set_rows(txn, t, set)? {
        if let Some(row) = txn.table_get(t, &key)? {
            g(parse_page_row(&row)?.1);
        }
    }
    Ok(())
}

/// Whether the references below a paged collection are not its pages' alone to tell, in the skeletons before and after a join
/// that `reaches` it or not: an enum on its path hides it, or comes to or no more, a key on its path names one, which reads
/// while anything below it does, or is the key of another record too, which it reads joined with (spec/crdt.md §5.2, §5.6).
fn read_with_others(idx: &StatePages, set: &PageSet, skeletons: [&Fragment; 2], reaches: bool) -> bool {
    let [was, is] = skeletons.map(|f| f.shows(&set.path));
    if !reaches || !(was && is) {
        return reaches || was != is;
    }
    (0..set.path.len()).any(|n| {
        let (above, below) = set.path.split_at(n);
        let Some(Step::Entry(at)) = below.first() else { return false };
        let Some(k) = at.key() else { return false };
        let held = |f: &Fragment| matches!(f.at_steps(above), Some(Fragment::Map(m)) if m.live(k).into_iter().any(|(id, _)| id != at));
        let paged = |p: &Vec<Step>| p.starts_with(above) && matches!(p.get(n), Some(Step::Entry(id)) if id != at && id.key() == Some(k));
        k.holds_reference_or_link() || skeletons.into_iter().any(held) || idx.sets.keys().any(paged)
    })
}

/// The dots of the elements of the paged map or set `set`, and of those `d` joins into it, whose key or value another's has
/// too: they are read together (spec/crdt.md §5.5, §5.6), on whichever pages they lie. A scan of its index, which may name
/// elements gone.
fn read_together(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, set: &PageSet, d: Option<&Fragment>) -> Result<BTreeSet<Dot>> {
    let mut out = BTreeSet::new();
    let Some(t) = txn.table(tid, ak, KEY_TABLE)?.filter(|_| is_keyed(set)) else { return Ok(out) };
    let hashed = set.prefix().len() + 32;
    let mut last: Vec<u8> = Vec::new();
    scan_table(txn, t, &set.prefix(), Some(&set.end()), |k, _| {
        if last.get(..hashed) == k.get(..hashed) {
            out.extend([row_dot(&last, hashed)?, row_dot(&k, hashed)?]);
        }
        last = k;
        Ok(())
    })?;
    let mut new: BTreeMap<Vec<u8>, BTreeSet<Dot>> = BTreeMap::new();
    for (d, e) in d.iter().flat_map(|d| d.elem_dots(None, None).into_iter().map(move |e| (d, e))) {
        for v in d.index_values(&e) {
            let of = new.entry(key_row(set, &v, None)).or_default();
            if of.is_empty() {
                of.extend(key_dots(txn, tid, ak, set, &v)?);
            }
            of.insert(e.clone());
        }
    }
    out.extend(new.into_values().filter(|x| x.len() > 1).flatten());
    Ok(out)
}

/// Joins `d`, which may reset a paged collection or change its encoding (`touch_of` is `None`),
/// into the paged state `f` a page at a time instead of loading it whole: the skeleton joins
/// `d` (`j`); each page of a collection `d` reaches (`Fragment::reaches`) joins, below the
/// skeleton's and `d`'s spines along its path (`Fragment::spine`: all that a join's pruning
/// there depends on) with `d`'s elements in its range, and is written back; the new skeleton is
/// `j` reduced. That is the whole join: elements are independent per dot and a position is
/// pruned by the resets on its path alone (spec/crdt.md §4.2, §8). Not for a paged
/// sequence (its placement follows a join whole), a collection paged inside another's elements
/// (its path runs through pages), one whose references are not its pages' alone to tell (`read_with_others`) or `d` changing an
/// encoding above a paged collection: `Whole`.
/// `moved`: the references and large values it adds and removes, as a read of the whole counts them: elements read together
/// with one on another page are held until every page is joined (`read_together`). `dead`: the writes it superseded,
/// noted per join as a whole join notes them (the skeleton's, then each page's).
#[allow(clippy::too_many_arguments)]
pub(crate) fn join_reset(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &Fragment, d: &Fragment, moved: &mut crate::engine::refs::Delta, mut dead: Option<&mut Killed>) -> Result<Reset> {
    if nested(idx) || idx.sets.values().any(is_seq) || !idx.sets.keys().all(|p| d.steps_through(p)) {
        return Ok(Reset::Whole);
    }
    let s0 = f.reduced(&idx.paths);
    let mut j = s0.clone();
    let before = dead.as_ref().map(|_| Killed::before(&j, d));
    let mut changes = j.join(d.clone());
    if idx.sets.iter().any(|(p, set)| read_with_others(idx, set, [&s0, &j], d.reaches(p))) {
        return Ok(Reset::Whole);
    }
    moved.add(&s0, -1);
    if let (Some(k), Some(w)) = (dead.as_deref_mut(), before) {
        k.note(&w, &j, d);
    }
    let t = table(txn, tid, ak)?;
    let kt = txn.create_table(tid, ak, KEY_TABLE)?;
    let none = Paths::default();
    // `relay`: lay the state out again; `kept`: a reached collection keeps an element
    let (mut relay, mut kept, mut all) = (false, false, true);
    for (p, set) in idx.sets.iter_mut() {
        if !d.reaches(p) {
            all = false;
            continue;
        }
        let spine = s0.spine(p, None);
        let together = read_together(txn, tid, ak, set, d.at_steps(p))?;
        let mut held = [Fragment::default(), Fragment::default()];
        // counts a page's elements as a load reads them, those read together apart
        let mut count = |x: &Fragment, after: bool| {
            let mut x = std::borrow::Cow::Borrowed(x);
            if !together.is_empty()
                && let Some(t) = x.to_mut().take_elems(&together)
                && let Some(h) = held.get_mut(usize::from(after))
            {
                h.join(t);
            }
            moved.add(&x, if after { 1 } else { -1 });
        };
        let mut found = false;
        for key in set_rows(txn, t, set)? {
            let Some(row) = txn.table_get(t, &key)? else { continue };
            let (r, pg) = parse_page_row(&row)?;
            let mut g = spine.clone();
            // the state's own page under its own skeleton: nothing dies
            g.join(Fragment::wrap(&set.path, pg.clone()));
            if osis_base::costs::on() {
                // counted: scale tests read the most of a state a reset by pages holds at once
                osis_base::costs::peak("reset: state held", (j.approx_bytes() + g.approx_bytes() + pg.approx_bytes() + d.approx_bytes()) as u64);
            }
            // pruned by the skeleton, and after the join
            if let Some(x) = g.at_steps(p) {
                count(x, false);
            }
            let dp = d.spine(p, Some((r.0.as_ref(), r.1.as_ref())));
            let before = dead.as_ref().map(|_| Killed::before(&g, &dp));
            let ch = g.join(dp.clone());
            if let (Some(k), Some(w)) = (dead.as_deref_mut(), before) {
                k.note(&w, &g, &dp);
            }
            if let Some(x) = g.at_steps(p) {
                count(x, true);
            }
            found |= g.at_steps(p).is_some();
            let empty = pg.emptied().ok_or(Error::Corrupt("state page"))?;
            let c = match g.at_steps(p).and_then(|x| x.slot(set.enc)) {
                Some(osis_crdt::SlotRef::Frag(c)) => c,
                _ => &empty,
            };
            let now = c.elem_dots(r.0.as_ref(), r.1.as_ref());
            kept |= !now.is_empty();
            if ch.is_changed() {
                let mut dots = pg.elem_dots(None, None);
                dots.extend(now);
                dots.sort();
                dots.dedup();
                set.loaded = BTreeMap::from([(key.clone(), r.clone())]);
                if !dots.is_empty() && !rewrite_set(txn, t, kt, set, c, &none, &dots, Shred::No)? {
                    // one element alone outgrew a page: written as it is, laid out again below
                    txn.table_put(t, &key, page_row(&r, &page(c, &none, &r)?)?, Shred::No)?;
                    relay = true;
                }
                set.loaded.clear();
            }
            changes.merge(ch);
        }
        let [was, now] = held;
        moved.add(&was, -1);
        moved.add(&now, 1);
        // a collection whose position the join pruned (no page's join holds it; every set has
        // its first page) is no longer paged: laid out again, as a whole layout leaves no set
        // there (its emptied first page would stay otherwise)
        relay |= !found;
    }
    idx.unload();
    // a collection now under another encoding (a `Slots` leaf, or gone into a register's
    // embedding) is no longer paged there
    relay |= !idx.sets.iter().all(|(p, set)| j.at_steps(p).is_none_or(|x| x.encoding() == set.enc));
    let skeleton = j.reduced(&idx.paths);
    moved.add(&skeleton, 1);
    let unit = unit_state(&skeleton, idx)?;
    if relay || holds_large(&skeleton, unit.len())? || all && !kept && skeleton.is_empty() {
        let mut m = j;
        for set in idx.sets.values() {
            each_page(txn, t, set, |pg| {
                if osis_base::costs::on() {
                    osis_base::costs::peak("reset: state held", (m.approx_bytes() + pg.approx_bytes() + d.approx_bytes()) as u64);
                }
                m.join(Fragment::wrap(&set.path, pg));
            })?;
        }
        return Ok(Reset::Laid { state: (!m.is_empty()).then_some(m), changes });
    }
    Ok(Reset::Paged { skeleton, unit, changes })
}

/// Whether `over` joins a page at a time (`osis_crdt::Joined`) into the paged state of reduced
/// skeleton `s` read without the writes `pre` names: as `join_reset`, no paged sequence, no
/// collection paged inside another's elements, and every paged collection keeps its encoding.
pub(crate) fn joins_by_page(idx: &StatePages, s: &Fragment, over: &Fragment, pre: &dyn Fn(&Dot) -> bool) -> bool {
    if nested(idx) || idx.sets.values().any(is_seq) || !idx.sets.keys().all(|p| over.steps_through(p)) {
        return false;
    }
    let mut j = s.clone();
    j.remove_gone(pre);
    j.join(over.clone());
    idx.sets.iter().all(|(p, set)| j.at_steps(p).is_none_or(|x| x.encoding() == set.enc))
}
