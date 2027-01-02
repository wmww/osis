//! A join that resets a paged collection, done a page at a time.

use super::*;
use crate::engine::refs::Effect;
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
/// `d` (`j`); each page of a collection `d` writes at, in or above joins, below the
/// skeleton's and `d`'s spines along its path (`Fragment::spine`: all that a join's pruning
/// there depends on) with `d`'s elements in its range, and is written back; the new skeleton is
/// `j` reduced. That is the whole join: elements are independent per dot and a position is
/// pruned by the resets on its path alone (spec/crdt.md §4.2, §8). Not for a paged
/// sequence (its placement follows a join whole), a collection paged inside another's elements
/// (its path runs through pages), one below an entry read with another, or `d` changing an
/// encoding above a paged collection: `Whole`.
///
/// What it moves is counted from the state's root, so that what hides or makes a page's elements there tells of them: the skeleton,
/// each paged collection present in it or not, then what each page's elements add below it. Elements read together with one on
/// another page are held until every page is joined (`read_together`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn join_reset(txn: &mut Transaction<'_>, tid: &Tid, ak: &Ak, idx: &mut StatePages, f: &Fragment, d: &Fragment, moved: &mut Effect, dates: bool) -> Result<Reset> {
    let s0 = f.reduced(&idx.paths);
    let mut j = s0.clone();
    let mut changes = j.join(d.clone());
    let apart = |s: &Fragment| {
        let mut s = s.clone();
        idx.sets.values().for_each(|x| s.hold_part(&x.path, x.enc, x.id));
        idx.sets.keys().all(|p| s.apart(p))
    };
    if nested(idx) || idx.sets.values().any(is_seq) || !idx.sets.keys().all(|p| d.steps_through(p)) || !apart(&s0) || !apart(&j) {
        return Ok(Reset::Whole);
    }
    moved.killed |= dates && Effect::kills(&s0, d, &j);
    let t = table(txn, tid, ak)?;
    let kt = txn.create_table(tid, ak, KEY_TABLE)?;
    let none = Paths::default();
    // `relay`: lay the state out again; `kept`: a collection written keeps an element
    let (mut relay, mut kept, mut all) = (false, false, true);
    // the skeleton before and after, each collection present there as it is
    let mut at = [s0.clone(), j.reduced(&idx.paths)];
    for (p, set) in idx.sets.iter_mut() {
        let empty = Fragment::empty(set.enc).unwrap_or_default();
        let above = s0.spine(p, None);
        let over = d.spine(p, Some((None, None)));
        let mut there = [&s0, &j].map(|x| x.at_steps(p).is_some_and(Fragment::present));
        if over.is_empty() {
            all = false;
            // only whether it is present may count, for a key above it
            if p.iter().any(|s| matches!(s, Step::Entry(e) if e.key().is_some_and(Value::holds_reference_or_link))) {
                each_page(txn, t, set, |pg| there = there.map(|x| x || pg.present()))?;
            }
        } else {
            let mut joined = above.clone();
            joined.join(over);
            let below = [&above, &joined].map(|x| x.reduced(&idx.paths).holding(p, empty.clone()));
            // (the way down is read with each page's elements, and taken off as often once they are all read)
            let mut reads = [0, 0];
            let mut add = |after: bool, x: Fragment| {
                let i = usize::from(after);
                if let (Some(c), Some(n)) = (below.get(i), reads.get_mut(i)) {
                    *n += 1;
                    moved.refs.add(&c.holding(p, x), if after { 1 } else { -1 });
                }
            };
            let together = read_together(txn, tid, ak, set, d.at_steps(p))?;
            let mut held = [Fragment::default(), Fragment::default()];
            let mut count = |g: &Fragment, after: bool| {
                let Some(x) = g.at_steps(p) else { return };
                let i = usize::from(after);
                there.get_mut(i).into_iter().for_each(|t| *t |= x.present());
                let mut x = x.clone();
                if let (Some(t), Some(h)) = ((!together.is_empty()).then(|| x.take_elems(&together)).flatten(), held.get_mut(i)) {
                    h.join(t);
                }
                add(after, x);
            };
            let mut found = false;
            for key in set_rows(txn, t, set)? {
                let Some(row) = txn.table_get(t, &key)? else { continue };
                let (r, pg) = parse_page_row(&row)?;
                let mut g = above.clone();
                // the state's own page under its own skeleton: nothing dies
                g.join(Fragment::wrap(&set.path, pg.clone()));
                if osis_base::costs::on() {
                    // counted: scale tests read the most of a state a reset by pages holds at once
                    osis_base::costs::peak("reset: state held", (j.approx_bytes() + g.approx_bytes() + pg.approx_bytes() + d.approx_bytes()) as u64);
                }
                count(&g, false);
                let dp = d.spine(p, Some((r.0.as_ref(), r.1.as_ref())));
                let before = dates.then(|| g.clone());
                let ch = g.join(dp.clone());
                moved.killed |= before.is_some_and(|b| Effect::kills(&b, &dp, &g));
                count(&g, true);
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
                    set.loaded.clear();
                    set.loaded.insert(key.clone(), r.clone());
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
            add(false, was);
            add(true, now);
            let [(was, n), (now, m)] = [(&below[0], reads[0]), (&below[1], reads[1])];
            moved.refs.add(was, n);
            moved.refs.add(now, -m);
            // a collection whose position the join pruned (no page's join holds it; every set has
            // its first page) is no longer paged: laid out again, as a whole layout leaves no set
            // there (its emptied first page would stay otherwise)
            relay |= !found;
        }
        for (x, there) in at.iter_mut().zip(there) {
            if there {
                *x = x.holding(p, empty.clone());
            }
        }
    }
    let [was, now] = at;
    moved.refs.add(&was, -1);
    moved.refs.add(&now, 1);
    // a collection `d` writes in another encoding is read as the whole of it chooses (spec/crdt.md §7), and may be paged there
    // no longer
    relay |= !idx.sets.iter().all(|(p, set)| [d, &j].into_iter().all(|f| f.at_steps(p).is_none_or(|x| x.encoding() == set.enc)));
    let mut skeleton = j.reduced(&idx.paths);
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
    idx.unload(&mut skeleton);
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
