//! Local ops producing deltas (spec/crdt.md §2.3, §4.5, §5, §9): the counter allocator,
//! creation, replace, the structural diff with a `View`, path ops and value-to-value diff.

use crate::recs::Recs;
use crate::changes::Changes;
use crate::error::Error;
use crate::fragment::{Bag, BagKind, CaseWrite, Eid, Elem, Encoding, Entry, Enum, Fragment, Map, Meta, RegWrite, Register, Set, Struct, live_elems};
use crate::seq;
use crate::stamp::{CounterRange, Dot, Source, Stamp};
use crate::view::View;
use osis_base::{Float, Link, Value};
use std::collections::{BTreeMap, BTreeSet};

/// One writer's counters for one aspect's delta in one commit (§2.3). Commit-level writes share
/// the delta stamp `(ts, source, lo)`; creations and position writes take `lo, lo+1, ..` in op
/// order. The delta consumes `[lo, max(lo + 1, last + 1))`.
///
/// A commit-form writer does not know its commit ID before signing; it writes with a placeholder
/// source and the delta is re-read with the real one (own dots are `Src` 0 on the wire, §3.2).
#[derive(Clone, Debug)]
pub struct Writer {
    ts: osis_base::Ts,
    src: Source,
    lo: u64,
    next: u64,
    keyed: bool,
    copied: BTreeSet<Dot>,
    /// `kept`.
    kept: BTreeSet<Dot>,
    /// The writes that do not last as long as this delta (`renewing`).
    ending: BTreeSet<Dot>,
    /// The links that cannot be read here (`sparing`).
    unread: BTreeSet<Link>,
    /// `removed`.
    removed: BTreeSet<Link>,
}

/// The link for which `v` would read as absent, were that one unreadable (spec/data-model.md §6): itself, or its payload's.
pub(crate) fn link_of(mut v: &Value) -> Option<&Link> {
    while let Value::Enum(_, Some(p)) = v {
        v = p;
    }
    if let Value::Link(l) = v { Some(l) } else { None }
}

impl Writer {
    /// `lo` is the first unused counter of `src` for this aspect (≥ 1). Map removals are keyless.
    pub fn new(ts: osis_base::Ts, src: Source, lo: u64) -> Writer {
        let lo = lo.max(1);
        Writer { ts, src, lo, next: lo, keyed: false, copied: BTreeSet::new(), kept: BTreeSet::new(), ending: BTreeSet::new(), unread: BTreeSet::new(), removed: BTreeSet::new() }
    }
    /// Ops that leave nothing held by the writes `ending` (origin dots), which end before this delta does: a `Set` or
    /// `Add` writes again what it would keep of them (§9).
    pub fn renewing(mut self, ending: BTreeSet<Dot>) -> Writer {
        self.ending = ending;
        self
    }
    /// The origin dots of the writes a `Set` or `Add` found to read as asked and left as they are.
    pub fn kept(&self) -> &BTreeSet<Dot> {
        &self.kept
    }
    /// Ops whose `Set` leaves each element and entry that reads as absent for one of the links `unread`: its writer never saw it (§9).
    pub fn sparing(mut self, unread: BTreeSet<Link>) -> Writer {
        self.unread = unread;
        self
    }
    /// The links whose elements and entries a `Set` removed: where one cannot be read, the ops are to be run again `sparing` it.
    pub fn removed(&self) -> &BTreeSet<Link> {
        &self.removed
    }
    /// Whether the element, key or entry's value `v`, which a `Set` lacks, is left as unread (`sparing`).
    pub(crate) fn spares(&mut self, v: &Value) -> bool {
        let Some(l) = link_of(v) else { return false };
        self.unread.contains(l) || {
            self.removed.insert(*l);
            false
        }
    }
    /// Notes that the delta leaves what `f` reads as it is.
    fn keep(&mut self, f: &Fragment) {
        f.shown_writes(&mut self.kept);
    }
    fn keep_dot(&mut self, d: &Dot) {
        self.kept.insert(d.origin().clone());
    }
    /// Whether the write dotted `d` ends before this delta (`renewing`).
    pub(crate) fn ends(&self, d: &Dot) -> bool {
        !self.ending.is_empty() && self.ending.contains(d.origin())
    }
    /// Whether something `f` reads does (`ends`).
    pub(crate) fn ends_in(&self, f: &Fragment) -> bool {
        if self.ending.is_empty() {
            return false;
        }
        let mut shown = BTreeSet::new();
        f.shown_writes(&mut shown);
        !shown.is_disjoint(&self.ending)
    }
    /// Whether map removals carry the removed record's key (role aspects only,
    /// §5.6); else a removal is the dot's key-erased record.
    pub fn keyed_removals(mut self, on: bool) -> Writer {
        self.keyed = on;
        self
    }
    /// The origin dots of the writes whose content an undo wrote back (spec/history.md §14 Undo: from
    /// the undo buffer, or a text undelete's char): the undo takes the earliest expiry among them
    /// (spec/crdt.md §4.7).
    pub fn copied(&self) -> &BTreeSet<Dot> {
        &self.copied
    }
    /// Notes that the undo writes back the content of `f`'s writes.
    pub(crate) fn copy_from(&mut self, f: &Fragment) {
        f.shown_writes(&mut self.copied);
    }
    /// Notes that the undo writes back the content of the write dotted `d`.
    pub(crate) fn copy_dot(&mut self, d: &Dot) {
        self.copied.insert(d.origin().clone());
    }
    /// The record a removal of entry record `id` writes (§5.6).
    pub(crate) fn removal(&self, id: &Eid) -> Eid {
        if self.keyed { id.clone() } else { Eid::erased(id.dot.clone()) }
    }
    /// Stamp of every commit-level write (register values, resets, flags, case, `W`).
    pub fn delta_stamp(&self) -> Stamp {
        Stamp::new(self.ts, self.src.clone(), self.lo)
    }
    /// A fresh counter for an element creation or position write.
    pub fn fresh(&mut self) -> Stamp {
        let s = Stamp::new(self.ts, self.src.clone(), self.next);
        self.next = self.next.saturating_add(1);
        s
    }
    /// The range this delta consumes so far.
    pub fn range(&self) -> CounterRange {
        CounterRange { lo: self.lo, hi: self.next.max(self.lo.saturating_add(1)) }
    }
    /// Whether `d` names an element created by this delta.
    pub(crate) fn made(&self, d: &Dot) -> bool {
        d.src == self.src && self.lo <= d.ctr && d.ctr < self.next
    }
}

/// One step of a path into an aspect value (notes/api.md): resolved against local state at
/// write time, never on the wire (§4.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathSeg {
    /// A struct field.
    Field(u64),
    /// A map entry by key (writes go into its live records as `key_writes` says, §5.6).
    Key(Value),
    /// The payload of the current enum case.
    Case(u64),
    /// A list element by visible index.
    Index(usize),
}

/// An op at a path (§5.x).
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Make the position read `v`: structural diff (§9). A map key that is not live is put (a
    /// path op into it creates the entry unless its path goes on through a field or case,
    /// §5.6). An entry so created by an expiring delta goes with its creation at T (§4.7): others'
    /// writes inside it stay held and read as at a node that never held it.
    Set(Value),
    /// Reset, then create `v`.
    Replace(Value),
    /// Writes `v` whole with no diff and no reset (§5.6 `put_new`): at a map key a new entry
    /// whatever is live there (a concurrent put's shape); at a register position a register
    /// write (even when equal); refused anywhere else.
    Put(Value),
    /// `remove_aspect`: reset with nothing after (root only).
    RemoveAspect,
    /// Set add.
    Add(Value),
    /// Set remove (by value) or map key remove.
    Remove(Value),
    /// Bag contribution: counter increment, max/min observation.
    Inc(Value),
    /// Sequence insert before visible index `at` (§5.7): list items, or strings whose chars a
    /// text inserts.
    Insert { at: usize, items: Vec<Value> },
    /// Sequence delete of `len` visible elements from `at` (§5.7).
    Delete { at: usize, len: usize },
    /// `Insert` with its anchor resolved (§5.7, §6.1): after the visible element `anchor`
    /// (`None`: HEAD). A caller holding the placement apart (a node's stored placement) writes
    /// by anchor without the state's placement; the anchor's record must be in the state. The new
    /// elements land right after the anchor when the writer's `ts` is above every stamp of the
    /// sequence (§2.2: true of a node's own commits).
    InsertAfter { anchor: Option<Dot>, items: Vec<Value> },
    /// `Delete` with its range resolved (§5.7): `dots` is the slice of the placement order from
    /// the first to the last visible element deleted, hidden elements inside included. Each must
    /// lie in a record of the state.
    DeleteDots { dots: Vec<Dot> },
    /// Sequence move of `len` visible elements from `at` so the range starts at index `to` of the
    /// sequence without it (§5.7).
    Move { at: usize, len: usize, to: usize },
    /// Sequence edit from `base` to `new` (`diff_values`), rebased onto the current sequence by
    /// matching `base` to its read (notes/api.md `edit`).
    Edit { base: Value, new: Value },
}

/// An op with its path.
#[derive(Clone, Debug, PartialEq)]
pub struct PathOp {
    pub path: Vec<PathSeg>,
    pub op: Op,
}

fn int_key(k: &Value) -> Result<u64, Error> {
    k.as_uint().ok_or(Error::Mismatch("struct key is not a uint"))
}

fn number(v: &Value) -> Result<(), Error> {
    match v {
        Value::Int(_) | Value::Float(_) => Ok(()),
        _ => Err(Error::Mismatch("bag contribution is not a number")),
    }
}

/// The encoding writes at a view's position use for `v` (§3.1: `any` takes the value's kind).
pub(crate) fn encoding_for<V: View>(view: &V, v: &Value) -> Encoding {
    view.encoding().unwrap_or_else(|| Encoding::of_value(v))
}

fn reg(w: &Writer, v: Value) -> Fragment {
    Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: w.delta_stamp(), value: v }) })
}

/// A new set element: a fresh dot and its value register, written only by this creation
/// (§3.2, §5.5), whatever the element type.
pub(crate) fn set_elem(w: &mut Writer, v: Value) -> (Dot, Elem) {
    let d = w.fresh().dot;
    (d, Elem::of_frag(reg(w, v)))
}

fn contribution(w: &mut Writer, kind: BagKind, v: Value) -> Fragment {
    let d = w.fresh().dot;
    let elems = Recs::from([(d, Elem::of_frag(reg(w, v)))]);
    Fragment::Bag(Bag { kind, meta: Meta::default(), elems })
}

/// A new map entry of key `k`: a fresh dot, whose stamp is the creation's (§5.6), holding what
/// `content` writes after it; `None` if it writes nothing (the dot stays consumed).
pub(crate) fn new_entry(w: &mut Writer, k: Value, content: impl FnOnce(&mut Writer) -> Result<Option<Fragment>, Error>) -> Result<Option<(Eid, Entry)>, Error> {
    let st = w.fresh();
    let Some(frag) = content(w)? else { return Ok(None) };
    Ok(Some((Eid::new(st.dot.clone(), Some(k)), Entry { reset: None, frag: Some(Box::new(frag)), created: Some(st) })))
}

fn with_w(w: &Writer, empty: bool) -> Meta {
    Meta { w: empty.then(|| w.delta_stamp()), ..Meta::default() }
}

/// The writes creating `v` from nothing (§9 "absent S"): composites without content get an
/// explicit `W`. A link (a chunked large value) fits only a register position.
pub fn create<V: View>(w: &mut Writer, view: &V, v: &Value) -> Result<Fragment, Error> {
    let enc = encoding_for(view, v);
    Ok(match (enc, v) {
        (Encoding::Register, v) => reg(w, v.clone()),
        (Encoding::Counter | Encoding::Max | Encoding::Min, v) => {
            number(v)?;
            contribution(w, enc.bag_kind().ok_or(Error::Mismatch("bag"))?, v.clone())
        }
        (Encoding::Struct, Value::Map(kv)) => {
            let meta = with_w(w, kv.is_empty());
            let mut fields = BTreeMap::new();
            for (k, fv) in kv {
                let id = int_key(k)?;
                if let Some(fview) = view.field(id) {
                    fields.insert(id, create(w, &fview, fv)?);
                }
            }
            Fragment::Struct(Struct { meta, fields })
        }
        (Encoding::Enum, Value::Enum(id, p)) => {
            let case = Some(CaseWrite { stamp: w.delta_stamp(), case: *id });
            let mut payloads = BTreeMap::new();
            if let (Some(pview), Some(pv)) = (view.case(*id), p) {
                payloads.insert(*id, create(w, &pview, pv)?);
            }
            Fragment::Enum(Enum { meta: Meta::default(), case, payloads })
        }
        (Encoding::Set, Value::Set(items)) => {
            let meta = with_w(w, items.is_empty());
            let elems = items.iter().map(|it| set_elem(w, it.clone())).collect();
            Fragment::Set(Set::new(meta, elems))
        }
        (Encoding::Map, Value::Map(kv)) => {
            let meta = with_w(w, kv.is_empty());
            let mut entries = BTreeMap::new();
            for (k, val) in kv {
                let vv = view.entry(k).ok_or(Error::Mismatch("map without value type"))?;
                entries.extend(new_entry(w, k.clone(), |w| create(w, &vv, val).map(Some))?);
            }
            Fragment::Map(Map::new(meta, entries.into()))
        }
        (Encoding::List | Encoding::Text, v) => Fragment::Seq(seq::create(w, enc == Encoding::Text, view, v)?),
        _ => return Err(Error::Mismatch("value does not fit the encoding")),
    })
}

/// Reset, then the writes of a diff against absent (§9 last line).
pub fn replace<V: View>(w: &mut Writer, view: &V, v: &Value) -> Result<Fragment, Error> {
    let r = w.delta_stamp();
    let mut f = create(w, view, v)?;
    f.set_reset(Some(r));
    Ok(f)
}

/// A reset-only fragment of `enc` (`remove_aspect`, §5.x).
pub fn remove(w: &Writer, enc: Encoding) -> Result<Fragment, Error> {
    let mut f = Fragment::empty(enc).ok_or(Error::Mismatch("no fragment of this encoding"))?;
    f.set_reset(Some(w.delta_stamp()));
    Ok(f)
}

/// Map removals of the entries `ids` (dot and key) at the delta stamp, keyed as `w` says
/// (§5.6): a reset of entries whatever their liveness here (an explicit removal of an edge
/// already removed).
pub fn reset_entries(w: &Writer, ids: &[(Dot, Value)]) -> Fragment {
    let r = w.delta_stamp();
    let entries = ids.iter().map(|(d, k)| (w.removal(&Eid::new(d.clone(), Some(k.clone()))), Entry::tomb(&r))).collect();
    Fragment::Map(Map::new(Meta::default(), entries))
}

/// The slot of encoding `enc` at a position, present only. A slot not held beside a register
/// adds nothing to the register's embedding, so it is that embedding (§7 Canonical form).
pub(crate) fn present_slot(st: Option<&Fragment>, enc: Encoding) -> Option<std::borrow::Cow<'_, Fragment>> {
    slot_at(st, enc).filter(|s| s.present())
}

/// Fails where the position reads a value its slot of encoding `enc` holds nothing of (§7 Ops): an edit there would
/// make that slot the newest and hide the value from every reader, unasked.
pub(crate) fn edits(st: Option<&Fragment>, enc: Encoding) -> Result<(), Error> {
    let Some(st) = st.filter(|s| s.present()) else { return Ok(()) };
    let fits = match st.chosen_slot() {
        crate::state::SlotRef::Reg(r) => match r.write.as_ref().map(|w| &w.value) {
            Some(Value::Str(_)) => matches!(enc, Encoding::Register | Encoding::Text),
            Some(Value::Int(_) | Value::Float(_)) => enc == Encoding::Register || enc.bag_kind().is_some(),
            _ => enc == Encoding::Register,
        },
        // one written empty (`W`) hides nothing, as an untyped `{}` where the type has a struct
        crate::state::SlotRef::Frag(Fragment::Map(m)) if enc != Encoding::Map => m.meta.w.is_some() && !m.entries.keys().any(|id| m.is_live(id)),
        crate::state::SlotRef::Frag(f) => f.encoding() == enc,
    };
    if fits { Ok(()) } else { Err(Error::Mismatch("the value there is of another type: set it whole")) }
}

/// The slot of encoding `enc` at a position, present or not (`present_slot`).
fn slot_at(st: Option<&Fragment>, enc: Encoding) -> Option<std::borrow::Cow<'_, Fragment>> {
    let st = st?;
    let slot = match st.slot(enc) {
        Some(crate::state::SlotRef::Frag(f)) => std::borrow::Cow::Borrowed(f),
        Some(_) if matches!(st, Fragment::Register(_)) => std::borrow::Cow::Borrowed(st),
        Some(m) => std::borrow::Cow::Owned(m.to_fragment()),
        None => match st.slot(Encoding::Register)? {
            crate::state::SlotRef::Reg(r) => std::borrow::Cow::Owned(crate::state::embed(r, enc)?),
            crate::state::SlotRef::Frag(_) => return None,
        },
    };
    Some(slot)
}

/// Live map entry records: key to live records, ascending (§5.6).
pub(crate) fn live_entries(m: &Map) -> BTreeMap<&Value, Vec<&Eid>> {
    let mut out: BTreeMap<&Value, Vec<&Eid>> = BTreeMap::new();
    for id in m.entries.keys() {
        if let Some(k) = id.key()
            && m.is_live(id)
        {
            out.entry(k).or_default().push(id);
        }
    }
    out
}

/// Whether the writer's `view` shows no key or element but `v` itself as `v`: one holding a struct is shown with the fields
/// the writer's type has, so another may look like it, and a large one may hold one. Then it is looked up, and no other looked at.
pub(crate) fn itself_alone<V: View>(view: &V, v: &Value) -> bool {
    fn holds_struct(v: &Value) -> bool {
        match v {
            Value::Map(_) | Value::Link(_) => true,
            Value::List(x) => x.iter().any(holds_struct),
            Value::Set(x) => x.iter().any(holds_struct),
            Value::Enum(_, Some(p)) => holds_struct(p),
            _ => false,
        }
    }
    (!holds_struct(v) || matches!(v, Value::Link(_))) && view.project(v).is_some_and(|p| matches!(p, std::borrow::Cow::Borrowed(_)))
}

/// The live elements of a set that the writer's `view` of them shows as `v`.
fn shown_elems<'s, V: View>(s: &'s Set, view: &V, v: &Value) -> Vec<&'s Dot> {
    match itself_alone(view, v) {
        true => s.of_value(v).collect(),
        false => live_elems(&s.elems).filter(|(_, _, x)| projected(view, x).as_ref() == Some(v)).map(|(d, ..)| d).collect(),
    }
}

/// What a key reads as: the join of its live records' reads (§5.6).
pub(crate) fn key_state(m: &Map, ids: &[&Eid]) -> Option<Fragment> {
    let mut out: Option<Fragment> = None;
    for f in ids.iter().filter_map(|id| m.record_frag(id)) {
        match &mut out {
            None => out = Some(f.clone()),
            Some(o) => o.join_into(f.clone(), None, &mut Changes::new()),
        }
    }
    out
}

/// Writes `d`, made against what a key reads as (the join of its live records `ids`), into
/// those records (§5.6 Ops): each element or entry `d` writes into or onto, the outermost below
/// the key, goes into every record holding a write of it, or into every record when none holds
/// one (a creation); every other write goes into every record. A record so carries every write
/// into its own content and every write to the key as a whole, and its removal takes no other.
pub(crate) fn key_writes(m: &Map, ids: &[&Eid], d: Fragment) -> Vec<(Eid, Entry)> {
    let entry = |id: &Eid, f: Fragment| (id.clone(), Entry { reset: None, frag: Some(Box::new(f)), created: None });
    if let [id] = ids {
        return vec![entry(id, d)];
    }
    let recs: Vec<Option<&Fragment>> = ids.iter().map(|id| m.record_frag(id)).collect();
    route(&d, &recs).into_iter().zip(ids).filter_map(|(p, id)| Some(entry(id, p?))).collect()
}

/// The part of `d` each of the positions `recs` (one per record of a key, `key_writes`) takes;
/// `None` where it takes nothing.
fn route(d: &Fragment, recs: &[Option<&Fragment>]) -> Vec<Option<Fragment>> {
    let n = recs.len();
    let slots: Vec<Option<std::borrow::Cow<'_, Fragment>>> = recs.iter().map(|r| slot_at(*r, d.encoding())).collect();
    let recs: Vec<Option<&Fragment>> = slots.iter().map(|s| s.as_deref()).collect();
    // the records an element goes into: those holding a write of it, else (a creation) all
    let into = |holds: &dyn Fn(&Fragment) -> bool| -> Vec<bool> {
        let h: Vec<bool> = recs.iter().map(|r| r.is_some_and(holds)).collect();
        if h.contains(&true) { h } else { vec![true; n] }
    };
    let sub = |pick: &dyn Fn(&Fragment) -> Option<&Fragment>| -> Vec<Option<&Fragment>> { recs.iter().map(|r| r.and_then(pick)).collect() };
    let out: Vec<Fragment> = match d {
        Fragment::Register(_) | Fragment::Slots(_) => return vec![Some(d.clone()); n],
        Fragment::Struct(s) => {
            let mut out = vec![Struct { meta: s.meta.clone(), fields: BTreeMap::new() }; n];
            for (id, f) in &s.fields {
                let at = sub(&|r| if let Fragment::Struct(x) = r { x.fields.get(id) } else { None });
                for (o, p) in out.iter_mut().zip(route(f, &at)) {
                    o.fields.extend(p.map(|p| (*id, p)));
                }
            }
            out.into_iter().map(Fragment::Struct).collect()
        }
        Fragment::Enum(e) => {
            let mut out = vec![Enum { meta: e.meta.clone(), case: e.case.clone(), payloads: BTreeMap::new() }; n];
            for (id, f) in &e.payloads {
                let at = sub(&|r| if let Fragment::Enum(x) = r { x.payloads.get(id) } else { None });
                for (o, p) in out.iter_mut().zip(route(f, &at)) {
                    o.payloads.extend(p.map(|p| (*id, p)));
                }
            }
            out.into_iter().map(Fragment::Enum).collect()
        }
        Fragment::Set(s) => {
            let mut out = vec![BTreeMap::new(); n];
            for (dot, el) in &s.elems {
                let to = into(&|r| matches!(r, Fragment::Set(x) if x.elems.contains_key(dot)));
                out.iter_mut().zip(to).filter(|(_, t)| *t).for_each(|(o, _)| drop(o.insert(dot.clone(), el.clone())));
            }
            out.into_iter().map(|elems| Fragment::Set(Set::new(s.meta.clone(), elems.into()))).collect()
        }
        Fragment::Bag(b) => {
            let mut out = vec![BTreeMap::new(); n];
            for (dot, el) in &b.elems {
                let to = into(&|r| matches!(r, Fragment::Bag(x) if x.elems.contains_key(dot)));
                out.iter_mut().zip(to).filter(|(_, t)| *t).for_each(|(o, _)| drop(o.insert(dot.clone(), el.clone())));
            }
            out.into_iter().map(|elems| Fragment::Bag(Bag { kind: b.kind, meta: b.meta.clone(), elems: elems.into() })).collect()
        }
        Fragment::Map(x) => {
            let mut out = vec![BTreeMap::new(); n];
            for (id, en) in &x.entries {
                let to = into(&|r| matches!(r, Fragment::Map(y) if y.of_dot(&id.dot).next().is_some()));
                out.iter_mut().zip(to).filter(|(_, t)| *t).for_each(|(o, _)| drop(o.insert(id.clone(), en.clone())));
            }
            out.into_iter().map(|entries| Fragment::Map(Map::new(x.meta.clone(), entries.into()))).collect()
        }
        Fragment::Seq(s) => {
            let mut out = vec![crate::seq_span::Elems::new(); n];
            for (k, e) in s.elems() {
                // a range record is cut where the records it goes into change
                let to_at = |i: u64| {
                    let d = crate::seq_span::nth(k, i);
                    into(&|r| matches!(r, Fragment::Seq(x) if x.holds(&d)))
                };
                let (mut from, mut to) = (0, to_at(0));
                for i in 1..=e.span {
                    let next = (i < e.span).then(|| to_at(i));
                    if next.as_ref() == Some(&to) {
                        continue;
                    }
                    let (pd, pe) = crate::seq_span::piece(k, e, from, i - from);
                    out.iter_mut().zip(&to).filter(|(_, t)| **t).for_each(|(o, _)| drop(o.insert(pd.clone(), pe.clone())));
                    if let Some(t) = next {
                        (from, to) = (i, t);
                    }
                }
            }
            out.into_iter().map(|elems| Fragment::Seq(seq::Seq::new(s.text, s.meta.clone(), elems))).collect()
        }
    };
    out.into_iter().map(|f| (!f.is_empty()).then_some(f)).collect()
}

#[cfg(test)]
thread_local! {
    /// Stored map keys and set elements `diff` matched new keys and items against (tests).
    static VISITED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Notes `n` stored keys or elements visited (`VISITED`).
fn visited(_n: usize) {
    #[cfg(test)]
    VISITED.with(|v| v.set(v.get() + _n));
}

/// Stored keys and elements `diff` visited on this thread since the last call; resets (tests).
#[cfg(test)]
pub(crate) fn visited_probe() -> usize {
    VISITED.with(|v| v.replace(0))
}

fn projected<V: View>(view: &V, v: &Value) -> Option<Value> {
    view.project(v).map(|c| c.into_owned())
}

fn some_if_nonempty(f: Fragment) -> Option<Fragment> {
    (!f.is_empty()).then_some(f)
}

/// Writes that turn position `st` (any slots) into `v` under the writer's view (§9);
/// `None` when nothing changes.
pub fn diff<V: View>(w: &mut Writer, st: Option<&Fragment>, view: &V, v: &Value) -> Result<Option<Fragment>, Error> {
    // the app sees the position's read; writes go into the slot of the schema's encoding (§7)
    if let Some(cur) = st.filter(|s| s.present()).and_then(Fragment::read)
        && projected(view, &cur).as_ref() == Some(v)
        && let Some(st) = st.filter(|s| !w.ends_in(s))
    {
        w.keep(st);
        return Ok(None);
    }
    let enc = encoding_for(view, v);
    let Some(slot) = present_slot(st, enc) else { return create(w, view, v).map(Some) };
    let renew = w.ends_in(&slot);
    // an emptied collection is present by its `W`: written again where that ends
    let empty = enc != Encoding::Register && (matches!(v, Value::Set(x) if x.is_empty()) || matches!(v, Value::Map(x) if x.is_empty()) || matches!(v, Value::List(x) if x.is_empty()) || matches!(v, Value::Str(x) if x.is_empty()));
    let shown = slot.meta().and_then(|m| m.w.as_ref()).filter(|_| empty);
    let again = shown.is_some_and(|s| w.ends(&s.dot));
    shown.into_iter().for_each(|s| w.keep_dot(&s.dot));
    let mut out = match (enc, &*slot, v) {
        (Encoding::Register, _, v) => reg(w, v.clone()),
        // what it reads is the sum of contributions, so those left have to last
        (Encoding::Counter, ..) if renew => replace(w, view, v)?,
        (Encoding::Counter, _, Value::Int(n)) => {
            let c = match slot.read() {
                Some(Value::Int(c)) => c,
                _ => 0,
            };
            w.keep(&slot);
            match n.checked_sub(c) {
                Some(d) => contribution(w, BagKind::Counter, Value::Int(d)),
                None => replace(w, view, v)?,
            }
        }
        (Encoding::Counter, _, Value::Float(n)) => {
            let c = match slot.read() {
                Some(Value::Float(c)) => c.get(),
                Some(Value::Int(c)) => c as f64,
                _ => 0.0,
            };
            w.keep(&slot);
            contribution(w, BagKind::Counter, Value::Float(Float::new(n.get() - c)))
        }
        (Encoding::Counter | Encoding::Max | Encoding::Min, _, v) => replace(w, view, v)?,
        (Encoding::List | Encoding::Text, Fragment::Seq(s), v) => {
            // all it shows, as which of it is kept turns on which of it ends
            w.keep(&slot);
            Fragment::Seq(seq::diff(w, s, view, v)?.unwrap_or_else(|| seq::Seq::empty(s.text)))
        }
        (Encoding::Struct, Fragment::Struct(s), Value::Map(kv)) => {
            let mut out = BTreeMap::new();
            for (k, fv) in kv {
                let id = int_key(k)?;
                let Some(fview) = view.field(id) else { continue };
                let cur = s.fields.get(&id);
                // defaults are never materialized (§9)
                if cur.is_none_or(|c| !c.present()) && view.field_default(id).as_ref() == Some(fv) {
                    continue;
                }
                if let Some(d) = diff(w, cur, &fview, fv)? {
                    out.insert(id, d);
                }
            }
            Fragment::Struct(Struct { meta: Meta::default(), fields: out })
        }
        (Encoding::Enum, Fragment::Enum(e), Value::Enum(id, p)) => {
            if let Some(c) = e.case.as_ref().filter(|c| c.case == *id) {
                // a case that ends is written again, and what it holds is kept: some of it may not have read (§9)
                let case = w.ends(&c.stamp.dot).then(|| CaseWrite { stamp: w.delta_stamp(), case: *id });
                if case.is_none() {
                    w.keep_dot(&c.stamp.dot);
                }
                let payload = match (view.case(*id), p) {
                    (Some(pview), Some(pv)) => diff(w, e.payloads.get(id), &pview, pv)?,
                    _ => None,
                };
                Fragment::Enum(Enum { meta: Meta::default(), case, payloads: payload.map(|d| (*id, d)).into_iter().collect() })
            } else {
                replace(w, view, v)?
            }
        }
        (Encoding::Set, Fragment::Set(s), Value::Set(items)) => {
            let ev = view.element().ok_or(Error::Mismatch("set without element type"))?;
            let live: Vec<(&Dot, Option<Value>)> = live_elems(&s.elems).map(|(d, _, x)| (d, projected(&ev, &x))).collect();
            let held: BTreeSet<&Value> = live.iter().filter(|(d, _)| !w.ends(d)).filter_map(|(_, p)| p.as_ref()).collect();
            let mut elems = BTreeMap::new();
            let r = w.delta_stamp();
            visited(live.len());
            for (d, p) in &live {
                // what did not read is never removed (§9)
                if p.as_ref().is_some_and(|p| !items.contains(p) && !w.spares(p)) {
                    elems.insert((*d).clone(), Elem::tomb(&r));
                } else if !w.ends(d) {
                    w.keep_dot(d);
                }
            }
            for it in items {
                if !held.contains(it) {
                    let (d, e) = set_elem(w, it.clone());
                    elems.insert(d, e);
                }
            }
            Fragment::Set(Set::new(Meta::default(), elems.into()))
        }
        (Encoding::Map, Fragment::Map(m), Value::Map(kv)) => {
            let kview = view.key().ok_or(Error::Mismatch("map without key type"))?;
            let vview = view.element().ok_or(Error::Mismatch("map without value type"))?;
            // projected key to the live records of each stored key projecting to it, in stored
            // key order; a stored key is immutable (§5.6); opaque keys project to nothing
            let mut keyed: BTreeMap<Value, Vec<Vec<&Eid>>> = BTreeMap::new();
            for (k, ids) in live_entries(m) {
                if let Some(p) = projected(&kview, k) {
                    keyed.entry(p).or_default().push(ids);
                }
            }
            let mut entries = BTreeMap::new();
            let r = w.delta_stamp();
            for (k, ids) in &keyed {
                visited(ids.len());
                if kv.contains_key(k) || w.spares(k) {
                    continue;
                }
                for ids in ids {
                    // an entry whose value did not read is no more removed than one whose key did not
                    let value = key_state(m, ids).as_ref().and_then(Fragment::read);
                    if value.is_some_and(|v| projected(&vview, &v).is_none_or(|v| w.spares(&v))) {
                        continue;
                    }
                    ids.iter().for_each(|id| drop(entries.insert(w.removal(id), Entry::tomb(&r))));
                }
            }
            for (k, val) in kv {
                // every stored key the view projects to `k` is written against what it reads as,
                // into its live records (`key_writes`)
                let Some(stored) = keyed.get(k) else {
                    entries.extend(new_entry(w, k.clone(), |w| create(w, &vview, val).map(Some))?);
                    continue;
                };
                visited(stored.len());
                let mut lasts = false;
                for ids in stored {
                    // a record whose creation ends goes, with all in it: what it reads is written beside those that last
                    let (going, ids): (Vec<&Eid>, Vec<&Eid>) = ids.iter().partition(|id| w.ends(&id.dot));
                    entries.extend(going.into_iter().map(|id| (w.removal(id), Entry::tomb(&r))));
                    if ids.is_empty() {
                        continue;
                    }
                    lasts = true;
                    ids.iter().for_each(|id| w.keep_dot(&id.dot));
                    let cur = key_state(m, &ids);
                    if let Some(delta) = diff(w, cur.as_ref(), &vview, val)? {
                        entries.extend(key_writes(m, &ids, delta));
                    }
                }
                if !lasts {
                    entries.extend(new_entry(w, k.clone(), |w| create(w, &vview, val).map(Some))?);
                }
            }
            Fragment::Map(Map::new(Meta::default(), entries.into()))
        }
        _ => return Err(Error::Mismatch("value does not fit the encoding")),
    };
    if again && let Some(m) = out.meta_mut() {
        m.w = Some(w.delta_stamp());
    }
    Ok(some_if_nonempty(out))
}

/// A leaf op at a position whose current (joined) value is `cur` (§5.x ops).
pub(crate) fn leaf<V: View>(w: &mut Writer, cur: Option<&Fragment>, view: &V, op: &Op, root: bool) -> Result<Option<Fragment>, Error> {
    match op {
        Op::Set(v) => diff(w, cur, view, v),
        Op::Replace(v) => {
            let mut f = replace(w, view, v)?;
            // a nested register carries no `R`: its write implies one (§5.1)
            if !root && let Fragment::Register(r) = &mut f {
                r.reset = None;
            }
            Ok(Some(f))
        }
        // a composite would merge with what is there (union, second entry, second copy)
        Op::Put(v) => match create(w, view, v)? {
            f if f.encoding() == Encoding::Register => Ok(Some(f)),
            _ => Err(Error::Mismatch("put_new away from a map key needs a register position")),
        },
        Op::RemoveAspect => {
            if !root {
                return Err(Error::Mismatch("remove_aspect below the root"));
            }
            // a reset removes everything older at the root in every encoding (§7), so it is
            // written whatever is held: an untyped aspect held nowhere here takes a register's
            let enc = match (view.encoding(), cur) {
                (Some(e), _) => e,
                (None, Some(c)) => c.chosen().encoding(),
                (None, None) => Encoding::Register,
            };
            remove(w, enc).map(Some)
        }
        Op::Add(v) => {
            edits(cur, Encoding::Set)?;
            let ev = view.element().ok_or(Error::Mismatch("set without element type"))?;
            if let Some(Fragment::Set(s)) = present_slot(cur, Encoding::Set).as_deref()
                && let Some(d) = shown_elems(s, &ev, v).into_iter().find(|d| !w.ends(d))
            {
                w.keep_dot(d);
                return Ok(None);
            }
            let elems = BTreeMap::from([set_elem(w, v.clone())]);
            Ok(Some(Fragment::Set(Set::new(Meta::default(), elems.into()))))
        }
        Op::Remove(x) => {
            let r = w.delta_stamp();
            let enc = view.encoding().or_else(|| cur.map(|c| c.chosen().encoding()));
            enc.map_or(Ok(()), |e| edits(cur, e))?;
            let slot = enc.and_then(|e| present_slot(cur, e));
            match (enc, slot.as_deref()) {
                (Some(Encoding::Set), Some(Fragment::Set(s))) => {
                    let ev = view.element().ok_or(Error::Mismatch("set without element type"))?;
                    let elems: BTreeMap<Dot, Elem> = shown_elems(s, &ev, x).into_iter().map(|d| (d.clone(), Elem::tomb(&r))).collect();
                    Ok((!elems.is_empty()).then(|| Fragment::Set(Set::new(Meta::default(), elems.into()))))
                }
                (Some(Encoding::Map), Some(Fragment::Map(m))) => {
                    let kv = view.key().ok_or(Error::Mismatch("map without key type"))?;
                    let ids = match itself_alone(&kv, x) {
                        true => m.live_ids(x),
                        false => live_entries(m).into_iter().filter(|(k, _)| projected(&kv, k).as_ref() == Some(x)).flat_map(|(_, ids)| ids).collect(),
                    };
                    let entries: BTreeMap<Eid, Entry> = ids.into_iter().map(|id| (w.removal(id), Entry::tomb(&r))).collect();
                    Ok((!entries.is_empty()).then(|| Fragment::Map(Map::new(Meta::default(), entries.into()))))
                }
                (Some(Encoding::Set | Encoding::Map), None) => Ok(None),
                _ => Err(Error::Mismatch("remove needs a set or map")),
            }
        }
        Op::Inc(a) => {
            number(a)?;
            let enc = view.encoding().or_else(|| cur.map(|c| c.chosen().encoding()));
            let kind = enc.and_then(Encoding::bag_kind).ok_or(Error::Mismatch("inc needs a counter, max or min"))?;
            enc.map_or(Ok(()), |e| edits(cur, e))?;
            Ok(Some(contribution(w, kind, a.clone())))
        }
        Op::Insert { .. } | Op::Delete { .. } | Op::Move { .. } | Op::Edit { .. } | Op::InsertAfter { .. } | Op::DeleteDots { .. } => {
            let text = seq_text(view, op)?;
            let enc = if text { Encoding::Text } else { Encoding::List };
            edits(cur, enc)?;
            let slot = present_slot(cur, enc);
            let s = match slot.as_deref() {
                Some(Fragment::Seq(s)) => Some(s),
                _ => None,
            };
            Ok(seq::op(w, text, s, view, op)?.map(Fragment::Seq))
        }
    }
}

/// Whether sequence op `op` under `view` is a text op (else a list op).
pub(crate) fn seq_text<V: View>(view: &V, op: &Op) -> Result<bool, Error> {
    let enc = match op {
        Op::Edit { new, .. } => encoding_for(view, new),
        _ => view.encoding().ok_or(Error::Mismatch("sequence op needs a list or text type"))?,
    };
    match enc {
        Encoding::Text => Ok(true),
        Encoding::List => Ok(false),
        _ => Err(Error::Mismatch("sequence op needs a list or text")),
    }
}

/// The ops that turn `base` into `new` under `view`, exact by field, case, key, set value and
/// bag value (notes/api.md `edit`); sequences are delegated to `seq`. Applied
/// against the current state they leave everything the user did not change alone.
pub fn diff_values<V: View>(base: Option<&Value>, new: &Value, view: &V) -> Result<Vec<PathOp>, Error> {
    let mut out = Vec::new();
    diff_values_at(base, new, view, &mut Vec::new(), &mut out)?;
    Ok(out)
}

fn diff_values_at<V: View>(base: Option<&Value>, new: &Value, view: &V, path: &mut Vec<PathSeg>, out: &mut Vec<PathOp>) -> Result<(), Error> {
    if base == Some(new) {
        return Ok(());
    }
    let set = |path: &Vec<PathSeg>, out: &mut Vec<PathOp>| out.push(PathOp { path: path.clone(), op: Op::Set(new.clone()) });
    let Some(base) = base else {
        set(path, out);
        return Ok(());
    };
    match (encoding_for(view, new), base, new) {
        (Encoding::Struct, Value::Map(b), Value::Map(n)) => {
            for (k, nv) in n {
                let id = int_key(k)?;
                let Some(fview) = view.field(id) else { continue };
                path.push(PathSeg::Field(id));
                diff_values_at(b.get(k), nv, &fview, path, out)?;
                path.pop();
            }
        }
        (Encoding::Enum, Value::Enum(bi, Some(bp)), Value::Enum(ni, Some(np))) if bi == ni => match view.case(*ni) {
            Some(pview) => {
                path.push(PathSeg::Case(*ni));
                diff_values_at(Some(bp), np, &pview, path, out)?;
                path.pop();
            }
            None => set(path, out),
        },
        (Encoding::Map, Value::Map(b), Value::Map(n)) => {
            let vview = view.element().ok_or(Error::Mismatch("map without value type"))?;
            for k in b.keys().filter(|k| !n.contains_key(k)) {
                out.push(PathOp { path: path.clone(), op: Op::Remove(k.clone()) });
            }
            for (k, nv) in n {
                path.push(PathSeg::Key(k.clone()));
                diff_values_at(b.get(k), nv, &vview, path, out)?;
                path.pop();
            }
        }
        (Encoding::Set, Value::Set(b), Value::Set(n)) => {
            for x in b.difference(n) {
                out.push(PathOp { path: path.clone(), op: Op::Remove(x.clone()) });
            }
            for x in n.difference(b) {
                out.push(PathOp { path: path.clone(), op: Op::Add(x.clone()) });
            }
        }
        (Encoding::Counter, Value::Int(b), Value::Int(n)) => match n.checked_sub(*b) {
            Some(d) => out.push(PathOp { path: path.clone(), op: Op::Inc(Value::Int(d)) }),
            None => set(path, out),
        },
        (Encoding::Counter, Value::Float(b), Value::Float(n)) => {
            out.push(PathOp { path: path.clone(), op: Op::Inc(Value::Float(Float::new(n.get() - b.get()))) })
        }
        // an observation beside the others', where it can be one
        (Encoding::Max, b, n) if n > b => out.push(PathOp { path: path.clone(), op: Op::Inc(n.clone()) }),
        (Encoding::Min, b, n) if n < b => out.push(PathOp { path: path.clone(), op: Op::Inc(n.clone()) }),
        (Encoding::List | Encoding::Text, b, n) => out.push(seq::diff_values(b, n, path)),
        _ => set(path, out),
    }
    Ok(())
}

/// Joins `b` into a clone of `a` under `e` (used to see the delta's own writes over the state).
/// `a` must be pruned (any state built by join, decode or the ops is): it is pruned again only
/// when a reset `e` comes from above, which keeps cached placements.
pub(crate) fn joined(a: Option<&Fragment>, b: Option<&Fragment>, e: Option<&Stamp>) -> Option<Fragment> {
    let mut ch = Changes::new();
    let mut out = a.cloned();
    #[cfg(debug_assertions)]
    if let (Some(x), None) = (&out, e) {
        let pruned = || {
            let mut p = x.clone();
            p.prune(None, &mut Changes::new());
            p == *x
        };
        // (what looks at more than is loaded tells nothing)
        let (pruned, missed) = crate::recs::of_loaded(|| crate::recs::asking(pruned));
        debug_assert!(pruned || missed.values().any(crate::recs::Missed::any), "joined: state not pruned");
    }
    if let (Some(x), Some(_)) = (&mut out, e) {
        x.prune(e, &mut ch);
    }
    match (out, b) {
        (None, None) => None,
        (Some(x), None) => Some(x),
        (x, Some(y)) => {
            let mut x = x.unwrap_or_default();
            x.join_into(y.clone(), e, &mut ch);
            Some(x)
        }
    }
}
