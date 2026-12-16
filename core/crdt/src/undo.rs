//! Undo (spec/crdt.md §5 per encoding, spec/history.md §14 the rules): an undo commit's delta is ordinary writes chosen per write of the
//! original delta, cancel per dot, so the aspect reads as before the commit where nothing but
//! undos changed it since. Content removed or reset by the original comes from `before`, the
//! state just before it as the node's accessible history gives it; `restores` tells, by the writes'
//! kinds, whether it needs any.

use crate::error::Error;
use crate::fragment::{Bag, Eid, Elem, Entry, Enum, Fragment, Map, Meta, RegWrite, Register, Set, Struct};
use crate::ops::{Writer, create, key_state, present_slot, remove, replace};
use crate::paging::Step;
use crate::seq;
use crate::stamp::{CounterRange, Dot, Source};
use crate::view::View;
use std::collections::BTreeMap;

/// The original commit's delta for the aspect, with the facts undo needs.
pub struct Undone<'a> {
    /// The delta as joined (full stamps).
    pub delta: &'a Fragment,
    /// The original writer's source and counter range: elements it created.
    pub source: &'a Source,
    pub range: CounterRange,
}

impl Undone<'_> {
    pub(crate) fn made(&self, d: &Dot) -> bool {
        d.src == *self.source && self.range.contains(d.ctr)
    }
}

/// The undo delta for `undone` against the current `state` and the state `before` the undone
/// commit; `None` if nothing to write.
pub fn undo<V: View>(w: &mut Writer, undone: &Undone, state: &Fragment, before: &Fragment, view: &V) -> Result<Option<Fragment>, Error> {
    undo_at(w, undone, undone.delta, Some(state), Some(before), true, view, true)
}

/// The read of `b` (a position before the commit), noted as written back (`Writer::copied`).
fn before_read(w: &mut Writer, b: Option<&Fragment>) -> Option<osis_base::Value> {
    let f = b.filter(|f| f.present())?;
    let v = f.read()?;
    w.copy_from(f);
    Some(v)
}

/// The chosen slot of a position before the commit (§7).
fn chosen(b: Option<&Fragment>) -> Option<Fragment> {
    b.map(Fragment::chosen)
}

/// Whether the undo makes position `o` absent again: a composite or the aspect root, absent
/// before (`b`) below a position present before (`up`), whose current read (`s`) is what the
/// undone commit made it.
fn absent_before(o: &Fragment, s: Option<&Fragment>, b: Option<&Fragment>, up: bool, root: bool) -> bool {
    if !up || b.is_some_and(Fragment::present) || !(root || !matches!(o, Fragment::Register(_))) {
        return false;
    }
    let mut after = b.cloned().unwrap_or_default();
    after.join(o.clone());
    s.and_then(Fragment::read) == after.read()
}

/// Re-inserts the pre-reset value; `None` when there was none: the delta's other writes then
/// get their own rules.
fn undo_reset<V: View>(w: &mut Writer, b: Option<&Fragment>, view: &V) -> Result<Option<Fragment>, Error> {
    before_read(w, b).map(|v| replace(w, view, &v)).transpose()
}

/// Undo of `o`, the delta at one position, against `s` there now and `b` there before; `up`:
/// whether the enclosing position was present before.
#[allow(clippy::too_many_arguments)]
fn undo_at<V: View>(w: &mut Writer, u: &Undone, o: &Fragment, s: Option<&Fragment>, b: Option<&Fragment>, up: bool, view: &V, root: bool) -> Result<Option<Fragment>, Error> {
    let r = w.delta_stamp();
    if absent_before(o, s, b, up, root) {
        return remove(w, o.encoding()).map(Some);
    }
    let here = b.is_some_and(Fragment::present);
    let slot = present_slot(s, o.encoding());
    let slot = slot.as_deref();
    let out = match o {
        Fragment::Register(reg) => {
            if reg.reset.is_some()
                && let Some(f) = undo_reset(w, b, view)?
            {
                return Ok(Some(f));
            }
            // only while the register reads what the undone write wrote (an undo restoring it
            // included, so undo steps back through repeated edits)
            let Some(ow) = reg.write.as_ref() else { return Ok(None) };
            let cur = match &slot {
                Some(Fragment::Register(x)) => x.write.as_ref().map(|x| &x.value),
                _ => None,
            };
            if cur != Some(&ow.value) {
                return Ok(None);
            }
            match before_read(w, b) {
                Some(v) => Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: r, value: v }) }),
                // absent before: a root is reset above; a nested register carries no reset
                None => return Ok(None),
            }
        }
        Fragment::Bag(x) => {
            let prev = chosen(b);
            let pe = match &prev {
                Some(Fragment::Bag(p)) => Some(&p.elems),
                _ => None,
            };
            let reset = x.meta.reset.is_some();
            let mut elems = BTreeMap::new();
            // §5.2: cancel the undone commit's own contributions, and re-add the live ones it
            // reset, or those it cancelled (it was an undo: redo)
            let mut back = Vec::new();
            for (d, e) in &x.elems {
                if u.made(d) && (reset || e.frag.is_some()) {
                    elems.insert(d.clone(), Elem::tomb(&r));
                } else if !reset && e.reset.is_some() {
                    back.extend(pe.and_then(|p| p.get_key_value(d)));
                }
            }
            if reset {
                back.extend(pe.into_iter().flatten());
            }
            let ev = view.element();
            for (pd, e) in back {
                let Some((f, v)) = e.frag.as_deref().and_then(|f| Some((f, f.read()?))) else { continue };
                w.copy_dot(pd);
                w.copy_from(f);
                // created under the element view, else a register write at the undo's stamp
                let d = w.fresh().dot;
                let f = match &ev {
                    Some(ev) => create(w, ev, &v)?,
                    None => Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: r.clone(), value: v }) }),
                };
                elems.insert(d, Elem::of_frag(f));
            }
            Fragment::Bag(Bag { kind: x.kind, meta: Meta::default(), elems })
        }
        Fragment::Set(x) => {
            if x.meta.reset.is_some()
                && let Some(f) = undo_reset(w, b, view)?
            {
                return Ok(Some(f));
            }
            let prev = chosen(b);
            let pe = match &prev {
                Some(Fragment::Set(p)) => Some(&p.elems),
                _ => None,
            };
            let hiding = pe.map(crate::fragment::removed).unwrap_or_default();
            // a held element of `prev` live there: its value and content
            let live = |d: &Dot, e: &'_ Elem| -> Option<osis_base::Value> { if crate::fragment::hidden(d, e, &hiding) { None } else { e.frag.as_deref()?.read() } };
            let mut elems = BTreeMap::new();
            // what the undone delta removed and was live before it: a removed dot, or an element
            // of a value removal's tid in the parts it names (§5.5); each value back once, with a
            // fresh dot
            let mut back: BTreeMap<osis_base::Value, (&Dot, &Fragment)> = BTreeMap::new();
            for (d, e) in &x.elems {
                if e.frag.is_some() && u.made(d) {
                    elems.insert(d.clone(), Elem::tomb(&r));
                    continue;
                }
                let Some(pe) = pe else { continue };
                if e.reset.is_some()
                    && let Some((pd, el)) = pe.get_key_value(d)
                    && let (Some(v), Some(f)) = (live(pd, el), el.frag.as_deref())
                {
                    back.entry(v).or_insert((pd, f));
                }
                if let Some(g) = &e.gone {
                    for (pd, el) in pe.iter().filter(|(pd, _)| g.seen.iter().any(|s| s.covers(pd))) {
                        if let (Some(v), Some(f)) = (live(pd, el).filter(|v| *v == g.value), el.frag.as_deref()) {
                            back.entry(v).or_insert((pd, f));
                        }
                    }
                }
            }
            for (v, (pd, f)) in back {
                w.copy_dot(pd);
                w.copy_from(f);
                let (nd, e) = crate::ops::set_elem(w, v);
                elems.insert(nd, e);
            }
            Fragment::Set(Set::new(Meta::default(), elems))
        }
        Fragment::Map(m) => {
            if m.meta.reset.is_some()
                && let Some(f) = undo_reset(w, b, view)?
            {
                return Ok(Some(f));
            }
            let vview = view.element().ok_or(Error::Mismatch("map without value type"))?;
            let prev = chosen(b);
            let cur = match &slot {
                Some(Fragment::Map(c)) => Some(c),
                _ => None,
            };
            let mut entries = BTreeMap::new();
            // removed entries, joined per key: a key held by several entries comes back as one
            // (re-adding each at the undo's one stamp would tie their registers)
            let mut removed: BTreeMap<osis_base::Value, (Fragment, Vec<Dot>)> = BTreeMap::new();
            // nested edits into existing entries, joined per key: one write to a key went into
            // several of its records (§5.6 Ops), and is undone once
            let mut edits: BTreeMap<&osis_base::Value, (Fragment, Vec<&Eid>)> = BTreeMap::new();
            for (id, e) in &m.entries {
                if e.frag.is_some() && u.made(&id.dot) {
                    entries.insert(w.removal(id), Entry::tomb(&r));
                } else if let (Some(f), Some(k)) = (&e.frag, id.key()) {
                    match edits.get_mut(k) {
                        Some((acc, ids)) => {
                            acc.join_into((**f).clone(), None, &mut crate::changes::Changes::new());
                            ids.push(id);
                        }
                        None => drop(edits.insert(k, ((**f).clone(), vec![id]))),
                    }
                } else if e.reset.is_some()
                    && let Some(Fragment::Map(p)) = &prev
                {
                    // the live records it removed: its own, or a key-erased record's every
                    // record of the dot (§5.6)
                    let hit: Vec<_> = p.of_dot(&id.dot).map(|(x, _)| x).filter(|x| (id.key.is_none() || *x == id) && p.is_live(x)).collect();
                    for x in hit {
                        let (Some(k), Some(f)) = (x.key(), p.record_frag(x)) else { continue };
                        match removed.get_mut(k) {
                            Some((acc, dots)) => {
                                acc.join_into(f.clone(), None, &mut crate::changes::Changes::new());
                                dots.push(x.dot.clone());
                            }
                            None => {
                                removed.insert(k.clone(), (f.clone(), vec![x.dot.clone()]));
                            }
                        }
                    }
                }
            }
            for (k, (f, ids)) in edits {
                // now and before, the key reads as the join of its live records; the undo goes
                // into those now live, else into the records the edit wrote
                let Some(&first) = ids.first() else { continue };
                let live = cur.map(|c| c.live_ids(k)).unwrap_or_default();
                let sub = cur.and_then(|c| entry_frag(c, first, k));
                let pre = if let Some(Fragment::Map(p)) = &prev { entry_frag(p, first, k) } else { None };
                let Some(c) = undo_at(w, u, &f, sub.as_ref(), pre.as_ref(), here, &vview, false)? else { continue };
                match cur {
                    Some(m) if !live.is_empty() => entries.extend(crate::ops::key_writes(m, &live, c)),
                    Some(m) => entries.extend(crate::ops::key_writes(m, &ids, c)),
                    None => drop(entries.insert(first.clone(), Entry { reset: None, frag: Some(Box::new(c)), created: None })),
                }
            }
            for (k, (f, dots)) in removed {
                let Some(v) = f.read() else { continue };
                // the key is the creations' value (§4.7)
                dots.iter().for_each(|d| w.copy_dot(d));
                w.copy_from(&f);
                entries.extend(crate::ops::new_entry(w, k, |w| create(w, &vview, &v).map(Some))?);
            }
            Fragment::Map(Map::new(Meta::default(), entries))
        }
        Fragment::Struct(Struct { meta, fields: xs }) | Fragment::Enum(Enum { meta, payloads: xs, .. }) => {
            let case = match o {
                Fragment::Enum(e) => Some(e.case.is_some()),
                _ => None,
            };
            // a case change is a reset (§5.4)
            if (meta.reset.is_some() || case == Some(true))
                && let Some(f) = undo_reset(w, b, view)?
            {
                return Ok(Some(f));
            }
            let prev = chosen(b);
            let mut out = BTreeMap::new();
            for (id, f) in xs {
                let (step, cview) = match case {
                    Some(_) => (Step::Case(*id), view.case(*id)),
                    None => (Step::Field(*id), view.field(*id)),
                };
                let Some(cview) = cview else { continue };
                // of an enum also a case not current before: a concurrent case write may show there
                let pre = prev.as_ref().and_then(|p| p.step(&step));
                if let Some(c) = undo_at(w, u, f, slot.and_then(|c| c.step(&step)), pre, here, &cview, false)? {
                    out.insert(*id, c);
                }
            }
            match case {
                Some(_) => Fragment::Enum(Enum { meta: Meta::default(), case: None, payloads: out }),
                None => Fragment::Struct(Struct { meta: Meta::default(), fields: out }),
            }
        }
        Fragment::Seq(x) => {
            if x.meta.reset.is_some()
                && let Some(f) = undo_reset(w, b, view)?
            {
                return Ok(Some(f));
            }
            let cur = match &slot {
                Some(Fragment::Seq(c)) => Some(c),
                _ => None,
            };
            let prev = chosen(b);
            let before = match &prev {
                Some(Fragment::Seq(p)) => Some(p),
                _ => None,
            };
            let ev = view.element();
            let mut nested = |w: &mut Writer, f: &Fragment, c: Option<&Fragment>, pre: Option<&Fragment>| match &ev {
                Some(ev) => undo_at(w, u, f, c, pre, here, ev, false),
                None => Ok(None),
            };
            return Ok(seq::undo(w, x, cur, before, u, view, &mut nested)?.map(Fragment::Seq));
        }
        Fragment::Slots(_) => return Err(Error::Mismatch("slots in a writer's delta")),
    };
    Ok((!out.is_empty()).then_some(out))
}

/// What a nested edit into record `id` of key `k` reads in map `m`: the join of the key's live
/// records (§5.6 path ops), or the record alone if none is live.
fn entry_frag(m: &Map, id: &Eid, k: &osis_base::Value) -> Option<Fragment> {
    key_state(m, &m.live_ids(k)).or_else(|| m.record_frag(id).cloned())
}

/// Whether undoing `u` writes back content the delta replaced (spec/history.md §14), judged by
/// its writes' kinds alone, never by what is held: a register or value write, a case write, a
/// reset, a removal, a move or a text flag do; taking away what the delta itself created (a
/// sequence insert, a set or bag add, a map entry's creation, with all nested in them) does not.
pub fn restores(u: &Undone) -> bool {
    restores_at(u, u.delta)
}

fn restores_at(u: &Undone, o: &Fragment) -> bool {
    if o.meta().is_some_and(|m| m.reset.is_some()) {
        return true;
    }
    match o {
        Fragment::Register(r) => r.reset.is_some() || r.write.is_some(),
        Fragment::Bag(x) => x.elems.values().any(|e| e.reset.is_some()),
        Fragment::Set(x) => x.elems.values().any(|e| e.reset.is_some() || e.gone.is_some()),
        Fragment::Map(m) => m.entries.iter().any(|(id, e)| e.reset.is_some() || (!u.made(&id.dot) && e.frag.as_deref().is_some_and(|f| restores_at(u, f)))),
        Fragment::Struct(x) => x.fields.values().any(|f| restores_at(u, f)),
        Fragment::Enum(x) => x.case.is_some() || x.payloads.values().any(|f| restores_at(u, f)),
        Fragment::Seq(x) => crate::seq_span::expand(x.elems().clone()).iter().any(|(dot, el)| {
            if el.created.is_some() && u.made(dot) {
                return false;
            }
            el.deleted.is_some()
                || el.pos.iter().any(|p| p.0.dot != *dot)
                || match &el.content {
                    crate::seq::SeqContent::Frag(f) => restores_at(u, f),
                    _ => false,
                }
        }),
        Fragment::Slots(_) => true,
    }
}

/// Whether `before`, joined from some of the writes made before `u`, holds all that undoing `u`
/// writes back, whatever the others wrote: at or above each place `u` replaced content it holds a
/// write that leaves nothing older standing there (a register or case write, a reset, the
/// creation of the record or element).
pub fn tells_before(u: &Undone, before: &Fragment) -> bool {
    tells_at(u, u.delta, Some(before))
}

fn tells_at(u: &Undone, o: &Fragment, b: Option<&Fragment>) -> bool {
    if !restores_at(u, o) {
        return true;
    }
    let chosen = chosen(b);
    let b = chosen.as_ref();
    let based = match b {
        Some(Fragment::Register(r)) => r.reset.is_some() || r.write.is_some(),
        Some(Fragment::Enum(e)) => e.meta.reset.is_some() || e.case.is_some(),
        Some(f) => f.reset().is_some(),
        None => false,
    };
    if based {
        return true;
    }
    if o.meta().is_some_and(|m| m.reset.is_some()) {
        return false;
    }
    match (o, b) {
        (Fragment::Bag(x), Some(Fragment::Bag(b))) => x.elems.iter().filter(|(d, e)| e.reset.is_some() && !u.made(d)).all(|(d, _)| b.elems.get(d).is_some_and(|e| e.frag.is_some())),
        (Fragment::Set(x), Some(Fragment::Set(b))) => x.elems.iter().all(|(d, e)| {
            let removed = e.reset.is_none() || u.made(d) || b.elems.get(d).is_some_and(|e| e.frag.is_some());
            let value = |g: &crate::fragment::Removal| b.elems.iter().any(|(pd, el)| g.seen.iter().any(|s| s.covers(pd)) && el.frag.as_deref().and_then(Fragment::read).as_ref() == Some(&g.value));
            removed && e.gone.as_ref().is_none_or(value)
        }),
        (Fragment::Map(x), Some(Fragment::Map(b))) => x.entries.iter().filter(|(id, _)| !u.made(&id.dot)).all(|(id, e)| {
            b.of_dot(&id.dot).any(|(_, e)| e.created.is_some())
                || e.reset.is_none() && e.frag.as_deref().is_none_or(|f| id.key().is_some_and(|k| tells_at(u, f, entry_frag(b, id, k).as_ref())))
        }),
        (Fragment::Struct(x), Some(b @ Fragment::Struct(_))) => x.fields.iter().all(|(id, f)| tells_at(u, f, b.step(&Step::Field(*id)))),
        (Fragment::Enum(x), Some(b @ Fragment::Enum(_))) => x.case.is_none() && x.payloads.iter().all(|(id, f)| tells_at(u, f, b.step(&Step::Case(*id)))),
        (Fragment::Seq(x), Some(Fragment::Seq(b))) => crate::seq_span::expand(x.elems().clone()).iter().all(|(d, el)| {
            el.created.is_some() && u.made(d) || crate::seq_span::find(b.elems(), d).is_some_and(|(_, e)| e.created.is_some())
        }),
        _ => false,
    }
}
