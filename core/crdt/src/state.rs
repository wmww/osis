//! Join, prune, presence and read over fragments (spec/crdt.md §4, §5, §7).
//!
//! `join_into` is delta-driven: it walks what the incoming fragment carries and prunes existing
//! content only where a reset rises, so a small delta costs only the elements it touches. Its
//! result equals the union of writes followed by a whole-state prune (§4.1, §4.2).

use crate::recs::Recs;
use crate::changes::Changes;
use crate::lifecycle::Keep;
use crate::fragment::{Bag, BagKind, CaseWrite, Eid, Elem, Encoding, Entry, Enum, Fragment, Map, Meta, RegWrite, Register, Set, Slots, Struct};
use crate::seq::{self, Seq, SeqContent};
use crate::stamp::{Dot, Stamp, max_opt};
use osis_base::{Float, Value};
use std::cmp::Ordering;
use std::collections::BTreeMap;

impl Default for Fragment {
    /// The empty state: a register with nothing in it.
    fn default() -> Fragment {
        Fragment::Register(Register::default())
    }
}

/// A last-writer-wins write: its stamp, and the copy order of its payload (§4.1): of two copies
/// of one write (equal stamps) the greater wins. Resets, `W`, flags, creations, values.
pub(crate) trait Write {
    fn stamp(&self) -> &Stamp;
    /// Copy order against another copy of the same write.
    fn copy_cmp(&self, _: &Self) -> Ordering {
        Ordering::Equal
    }
}

impl Write for Stamp {
    fn stamp(&self) -> &Stamp {
        self
    }
}

/// A flag write (`true` over `false`) or a creation or position write (`(stamp, anchor)`, the
/// greater anchor) of a sequence element.
impl<T: Ord> Write for (Stamp, T) {
    fn stamp(&self) -> &Stamp {
        &self.0
    }
    fn copy_cmp(&self, o: &Self) -> Ordering {
        self.1.cmp(&o.1)
    }
}

impl Write for RegWrite {
    fn stamp(&self) -> &Stamp {
        &self.stamp
    }
    fn copy_cmp(&self, o: &Self) -> Ordering {
        opt_value_cmp(Some(&self.value), Some(&o.value))
    }
}

impl Write for CaseWrite {
    fn stamp(&self) -> &Stamp {
        &self.stamp
    }
    fn copy_cmp(&self, o: &Self) -> Ordering {
        self.case.cmp(&o.case)
    }
}

/// Copy order of values (§4.1, §3.3): absent first, then canonical encodings
/// bytewise. `Value`'s order is that unless a link occurs on either side (it compares links by
/// content hash alone), so then the encodings are compared.
pub(crate) fn opt_value_cmp(a: Option<&Value>, b: Option<&Value>) -> Ordering {
    use osis_base::cbor::{encode, has_link};
    match (a, b) {
        (Some(x), Some(y)) if has_link(x) || has_link(y) => encode(x).cmp(&encode(y)),
        (Some(x), Some(y)) => x.cmp(y),
        _ => a.is_some().cmp(&b.is_some()),
    }
}

/// Last-writer-wins join: greater stamp wins and the loser dies; of two copies of one write the
/// greater in copy order (§4.1). Whether `d` took the
/// place.
pub(crate) fn join_write<W: Write>(s: &mut Option<W>, d: Option<W>, ch: &mut Changes) -> bool {
    let Some(d) = d else { return false };
    match s {
        Some(x) if x.stamp() == d.stamp() => {
            if x.copy_cmp(&d) == Ordering::Less {
                *x = d;
                ch.touch();
            }
            false
        }
        Some(x) if x.stamp() > d.stamp() => false,
        _ => {
            *s = Some(d);
            ch.touch();
            true
        }
    }
}

/// Drops write `w` if it does not survive `e`.
pub(crate) fn prune_write<W: Write>(w: &mut Option<W>, e: Option<&Stamp>, ch: &mut Changes) {
    if let (Some(x), Some(e)) = (w.as_ref(), e)
        && x.stamp() < e
    {
        ch.touch();
        *w = None;
    }
}

/// Joins a composite's reset and `W` under the parent's effective reset. Returns the effective
/// reset `E` and whether the own reset rose (existing children then need pruning).
fn join_meta(s: &mut Meta, d: Meta, e_parent: Option<&Stamp>, ch: &mut Changes) -> (Option<Stamp>, bool) {
    let raised = join_write(&mut s.reset, d.reset, ch);
    prune_write(&mut s.reset, e_parent, ch);
    let e = max_opt(e_parent.cloned(), s.reset.clone());
    // later wins
    match (&s.w, &d.w) {
        (_, None) => {}
        (Some(a), Some(b)) if a >= b => {}
        _ => {
            s.w = d.w;
            ch.touch();
        }
    }
    prune_write(&mut s.w, e.as_ref(), ch);
    (e, raised)
}

/// Prunes a composite's own reset (a nested reset below the parent's is a pruned write, §4.2)
/// and `W`; returns `E`.
fn prune_meta(m: &mut Meta, e_parent: Option<&Stamp>, ch: &mut Changes) -> Option<Stamp> {
    prune_write(&mut m.reset, e_parent, ch);
    let e = max_opt(e_parent.cloned(), m.reset.clone());
    prune_write(&mut m.w, e.as_ref(), ch);
    e
}

/// Prunes a keyed child map (struct fields, enum payloads), dropping empty children.
fn prune_children(c: &mut BTreeMap<u64, Fragment>, e: Option<&Stamp>, ch: &mut Changes) {
    c.retain(|_, f| {
        f.prune(e, ch);
        !f.is_empty()
    });
}

fn join_children(s: &mut BTreeMap<u64, Fragment>, d: BTreeMap<u64, Fragment>, e: Option<&Stamp>, ch: &mut Changes) {
    for (k, mut df) in d {
        match s.get_mut(&k) {
            Some(sf) => {
                sf.join_into(df, e, ch);
                if sf.is_empty() {
                    s.remove(&k);
                }
            }
            None => {
                df.prune(e, ch);
                if !df.is_empty() {
                    ch.touch();
                    s.insert(k, df);
                }
            }
        }
    }
}

/// Prunes an optional nested fragment under `e`, dropping it when empty.
fn prune_opt(f: &mut Option<Box<Fragment>>, e: Option<&Stamp>, ch: &mut Changes) {
    if let Some(x) = f {
        x.prune(e, ch);
        if x.is_empty() {
            *f = None;
        }
    }
}

fn join_opt(s: &mut Option<Box<Fragment>>, d: Option<Box<Fragment>>, e: Option<&Stamp>, ch: &mut Changes) {
    match (s.as_mut(), d) {
        (_, None) => {}
        (Some(x), Some(y)) => {
            x.join_into(*y, e, ch);
            if x.is_empty() {
                *s = None;
            }
        }
        (None, Some(mut y)) => {
            y.prune(e, ch);
            if !y.is_empty() {
                ch.touch();
                *s = Some(y);
            }
        }
    }
}

/// Prunes a set or bag element; `false` when the record goes (§4.2).
fn prune_elem(el: &mut Elem, e: Option<&Stamp>, ch: &mut Changes) -> bool {
    prune_write(&mut el.reset, e, ch);
    let ee = max_opt(e.cloned(), el.reset.clone());
    prune_opt(&mut el.frag, ee.as_ref(), ch);
    el.holds()
}

fn prune_elems(elems: &mut Recs<Dot, Elem>, e: Option<&Stamp>, ch: &mut Changes) {
    elems.retain(|_, el| prune_elem(el, e, ch));
}

fn join_elems(s: &mut Recs<Dot, Elem>, d: Recs<Dot, Elem>, e: Option<&Stamp>, ch: &mut Changes) {
    for (dot, mut de) in d {
        match s.get_mut(&dot) {
            Some(se) => {
                let raised = join_write(&mut se.reset, de.reset, ch);
                prune_write(&mut se.reset, e, ch);
                let ee = max_opt(e.cloned(), se.reset.clone());
                if raised {
                    prune_opt(&mut se.frag, ee.as_ref(), ch);
                }
                join_opt(&mut se.frag, de.frag, ee.as_ref(), ch);
                if !se.holds() {
                    s.remove(&dot);
                }
            }
            None => {
                if prune_elem(&mut de, e, ch) {
                    ch.touch();
                    s.insert(dot, de);
                }
            }
        }
    }
}

/// Joins a set or bag (its reset, `W` and elements) under the parent's effective reset.
fn join_coll(meta: &mut Meta, elems: &mut Recs<Dot, Elem>, dm: Meta, de: Recs<Dot, Elem>, e_parent: Option<&Stamp>, ch: &mut Changes) {
    let (e, raised) = join_meta(meta, dm, e_parent, ch);
    ch.of_records(elems.noted().on(), |ch| {
        if raised {
            elems.noted_mut().all();
            prune_elems(elems, e.as_ref(), ch);
        }
        join_elems(elems, de, e.as_ref(), ch);
    });
}

/// Prunes the records of one dot under `e` and every reset of theirs (§5.6): they are one entry. Then settles them
/// (`settle_dot`), but of a union under way (`Changes::raw`). Records left with no write go.
fn prune_dot(recs: &mut DotRecs, e: Option<&Stamp>, ch: &mut Changes) {
    for (_, en) in recs.iter_mut() {
        prune_write(&mut en.reset, e, ch);
    }
    let r = recs.iter().fold(None, |m, (_, en)| max_opt(m, en.reset.clone()));
    let ee = max_opt(e.cloned(), r);
    // contents of several records are settled as one
    let several = recs.iter().filter(|(_, en)| en.frag.is_some()).count() > 1;
    let mut quick = Changes::raw();
    for (_, en) in recs.iter_mut() {
        prune_opt(&mut en.frag, ee.as_ref(), if several { &mut quick } else { &mut *ch });
        prune_write(&mut en.created, ee.as_ref(), ch);
    }
    if quick.is_changed() {
        ch.touch();
    }
    if !ch.raw {
        settle_dot(recs, several, ee.as_ref(), ch);
    }
    recs.retain(|(_, en)| en.holds());
}

/// Settles the pruned records of one dot (§5.6): each write their join holds (§4.8 Which write) sits in one record, the
/// one carrying the greatest key of its copies (the key-erased record's lowest, `Eid` order), as the join of all its
/// copies (§4.1 copy order, the key a part of its own). So a record yields what a greater one holds a copy of,
/// and takes its writes as the records' join holds them (`Fragment::filter_by`). `inside`: what
/// they hold is not settled yet.
///
/// Invariant (security): the contents of several records are settled once, as one union, and nothing else here
/// descends twice. Whoever writes two records of each of many nested dots would else double the work with every level.
fn settle_dot(recs: &mut [(Eid, Entry)], inside: bool, ee: Option<&Stamp>, ch: &mut Changes) {
    // content held by one record alone has no copies; that of several is settled as one
    if inside && let [x] = recs.iter_mut().filter_map(|(_, en)| en.frag.as_deref_mut()).collect::<Vec<_>>().as_mut_slice() {
        settle(x);
    }
    let max = |f: fn(&Entry) -> &Option<Stamp>| recs.iter().fold(None, |m, (_, en)| max_opt(m, f(en).clone()));
    let (r, c) = (max(|en| &en.reset), max(|en| &en.created));
    // every write of the dot as the join of its copies
    let joined = (recs.iter().filter(|(_, en)| en.frag.is_some()).count() > 1).then(|| {
        let mut j = Fragment::default();
        recs.iter().filter_map(|(_, en)| en.frag.as_deref()).for_each(|f| j.join_into(f.clone(), ee, &mut Changes::raw()));
        settle(&mut j);
        j
    });
    // `recs` is in `Eid` order: from the greatest key down, each record yields what a greater one
    // holds a copy of
    let (mut r_at, mut c_at) = (false, false);
    let mut greater = Fragment::default();
    for (_, en) in recs.iter_mut().rev() {
        if en.reset.is_some() && (en.reset != r || std::mem::replace(&mut r_at, true)) {
            en.reset = None;
            ch.touch();
        }
        if en.created.is_some() && (en.created != c || std::mem::replace(&mut c_at, true)) {
            en.created = None;
            ch.touch();
        }
        let (Some(f), Some(j)) = (&mut en.frag, &joined) else { continue };
        let own = (**f).clone();
        f.filter_by(&[&slot_part(&greater, &own)], Keep::NotHeld);
        let mut x = slot_part(j, &own);
        x.filter_by(&[&**f], Keep::Held);
        x.prune(ee, &mut Changes::raw());
        if x != own {
            ch.touch();
        }
        if x.is_empty() {
            en.frag = None;
        } else {
            **f = x;
        }
        greater.join_into(own, ee, &mut Changes::raw());
    }
}

/// What union `j` holds at the positions of `f`, one of what it unites: O(`f`).
fn slot_part(j: &Fragment, f: &Fragment) -> Fragment {
    match (j, f) {
        (_, Fragment::Slots(_)) => j.clone(),
        (Fragment::Slots(s), _) => {
            let slots = s.slots.get(&f.encoding()).map(|x| (f.encoding(), x.positions_at(f)));
            Fragment::Slots(Slots { reg: s.reg.clone(), slots: slots.into_iter().collect() })
        }
        _ => j.positions_at(f),
    }
}

/// Settles every map dot of `f`, a pruned union (`Changes::raw`).
fn settle(f: &mut Fragment) {
    match f {
        Fragment::Register(_) | Fragment::Bag(_) | Fragment::Set(_) => {}
        Fragment::Struct(Struct { fields: m, .. }) | Fragment::Enum(Enum { payloads: m, .. }) => m.values_mut().for_each(settle),
        Fragment::Slots(s) => s.slots.values_mut().for_each(settle),
        Fragment::Seq(s) => {
            if s.elems().values().any(|e| matches!(e.content, SeqContent::Frag(_))) {
                for e in s.elems_mut().values_mut() {
                    if let SeqContent::Frag(x) = &mut e.content {
                        settle(x);
                    }
                }
            }
        }
        Fragment::Map(m) => each_dot(m, &mut |recs| {
            let r = recs.iter().fold(None, |m, (_, en)| max_opt(m, en.reset.clone()));
            settle_dot(recs, true, r.as_ref(), &mut Changes::raw());
            recs.retain(|(_, en)| en.holds());
        }),
    }
}

/// The records of one map dot, in `Eid` order.
type DotRecs = Vec<(Eid, Entry)>;

/// Calls `f` with the records of each dot of `m`, in turn.
fn each_dot(m: &mut Map, f: &mut dyn FnMut(&mut DotRecs)) {
    m.entries.edit(|held| {
        let mut out = BTreeMap::new();
        let mut run = DotRecs::new();
        for (id, en) in std::mem::take(held) {
            if run.first().is_some_and(|(g, _)| g.dot != id.dot) {
                f(&mut run);
                out.extend(run.drain(..));
            }
            run.push((id, en));
        }
        f(&mut run);
        out.extend(run);
        *held = out;
    });
}

/// Prunes every record of a map under `e` (§4.2, §5.6).
fn prune_entries(m: &mut Map, e: Option<&Stamp>, ch: &mut Changes) {
    each_dot(m, &mut |recs| prune_dot(recs, e, ch));
}

/// Joins records `d` into the map under `e`, a dot at a time (§5.6): each record's reset, content and creation under the
/// greatest reset of the dot, then the dot's records are settled together. What is there already is pruned only
/// where that reset rises.
fn join_entries(m: &mut Map, d: Recs<Eid, Entry>, e: Option<&Stamp>, ch: &mut Changes) {
    let mut it = d.into_iter().peekable();
    while let Some((id, de)) = it.next() {
        let dot = id.dot.clone();
        let mut incoming = vec![(id, de)];
        while let Some((x, _)) = it.peek()
            && x.dot == dot
        {
            incoming.extend(it.next());
        }
        let ids: Vec<Eid> = m.of_dot(&dot).map(|(x, _)| x.clone()).collect();
        let mut recs: BTreeMap<Eid, Entry> = ids.into_iter().filter_map(|x| m.entries.remove(&x).map(|en| (x, en))).collect();
        let was = recs.values().fold(None, |m, en| max_opt(m, en.reset.clone()));
        let r = incoming.iter().fold(was.clone(), |m, (_, en)| max_opt(m, en.reset.clone()));
        let ee = max_opt(e.cloned(), r.clone());
        let ee = ee.as_ref();
        if r != was {
            for en in recs.values_mut() {
                prune_opt(&mut en.frag, ee, ch);
                prune_write(&mut en.created, ee, ch);
            }
        }
        // contents of several records are settled as one
        let holding: std::collections::BTreeSet<&Eid> = recs.iter().chain(incoming.iter().map(|(x, en)| (x, en))).filter(|(_, en)| en.frag.is_some()).map(|(x, _)| x).collect();
        let several = holding.len() > 1;
        let mut quick = Changes::raw();
        for (id, de) in incoming {
            let se = recs.entry(id).or_default();
            join_write(&mut se.reset, de.reset, ch);
            prune_write(&mut se.reset, e, ch);
            join_opt(&mut se.frag, de.frag, ee, if several { &mut quick } else { &mut *ch });
            join_write(&mut se.created, de.created, ch);
            prune_write(&mut se.created, ee, ch);
        }
        if quick.is_changed() {
            ch.touch();
        }
        let mut recs: DotRecs = recs.into_iter().collect();
        if !ch.raw {
            settle_dot(&mut recs, several, ee, ch);
        }
        for (id, en) in recs.into_iter().filter(|(_, en)| en.holds()) {
            m.index_id(&id);
            m.entries.insert(id, en);
        }
    }
}

/// Splits a position into its register slot and non-register slots (§7).
pub(crate) fn parts(f: Fragment) -> (Option<Register>, BTreeMap<Encoding, Fragment>) {
    match f {
        Fragment::Slots(s) => (s.reg, s.slots),
        Fragment::Register(r) => (Some(r), BTreeMap::new()),
        f => (None, BTreeMap::from([(f.encoding(), f)])),
    }
}

/// The canonical position from its slots: empty slots go, a lone slot stands alone,
/// nothing is an empty register (§7 Canonical form).
pub(crate) fn assemble(reg: Option<Register>, mut slots: BTreeMap<Encoding, Fragment>) -> Fragment {
    let reg = reg.filter(|r| !Fragment::Register(r.clone()).is_empty());
    slots.retain(|_, f| !f.is_empty() && !reg.as_ref().is_some_and(|r| below_embedding(f, r)));
    let mut it = slots.into_iter();
    match (reg, it.len()) {
        (None, 0) => Fragment::default(),
        (Some(r), 0) => Fragment::Register(r),
        (None, 1) => it.next().map_or_else(Fragment::default, |(_, f)| f),
        (reg, _) => Fragment::Slots(Slots { reg, slots: it.collect() }),
    }
}

/// Whether slot `f` adds nothing to the embedding of register `r`: `f ⊔ embed(r) = embed(r)`
/// (§7 Canonical form).
fn below_embedding(f: &Fragment, r: &Register) -> bool {
    let Some(mut e) = embed(r, f.encoding()) else { return false };
    let mut ch = Changes::new();
    e.prune(None, &mut ch);
    let mut j = f.clone();
    j.join_into(e.clone(), None, &mut ch);
    j == e
}

/// The embedding of register `r` into encoding `target` (§7); `None` for register and slots.
pub(crate) fn embed(r: &Register, target: Encoding) -> Option<Fragment> {
    let mut f = match target {
        Encoding::Counter | Encoding::Max | Encoding::Min => {
            let mut elems = Recs::default();
            if let Some(w) = &r.write {
                let reg = Register { reset: None, write: Some(w.clone()) };
                elems.insert(w.stamp.dot.clone(), Elem::of_frag(Fragment::Register(reg)));
            }
            Fragment::Bag(Bag { kind: target.bag_kind()?, meta: Meta::default(), elems })
        }
        Encoding::Text => Fragment::Seq(Seq::new(true, Meta::default(), seq::embed_text(r))),
        _ => Fragment::empty(target)?,
    };
    // `None` for a register: it has no meta
    f.meta_mut()?.reset = max_opt(r.reset.clone(), r.write.as_ref().map(|w| w.stamp.clone()));
    Some(f)
}

impl Fragment {
    /// Joins `other` into the state at the root (§4.1).
    pub fn join(&mut self, other: Fragment) -> Changes {
        let mut ch = Changes::new();
        self.join_into(other, None, &mut ch);
        ch
    }

    /// Joins `other` (any encoding) into `self` under the parent's effective reset `e_parent`
    /// (§4.1, §4.2, §7), touching only what `other` carries and what a raised reset prunes.
    /// `self` must already be pruned under `e_parent`.
    pub fn join_into(&mut self, other: Fragment, e_parent: Option<&Stamp>, ch: &mut Changes) {
        if self.is_empty() {
            // nothing to join with: the other side, pruned (no empty register slot appears)
            *self = other;
            self.prune(e_parent, ch);
            if !self.is_empty() {
                ch.touch();
            }
            return;
        }
        let this = std::mem::take(self);
        *self = match (this, other) {
            (Fragment::Register(mut a), Fragment::Register(b)) => {
                join_write(&mut a.reset, b.reset, ch);
                prune_write(&mut a.reset, e_parent, ch);
                join_write(&mut a.write, b.write, ch);
                let e = max_opt(e_parent.cloned(), a.reset.clone());
                prune_write(&mut a.write, e.as_ref(), ch);
                drop_implied_reset(&mut a, ch);
                Fragment::Register(a)
            }
            (Fragment::Bag(mut a), Fragment::Bag(b)) if a.kind == b.kind => {
                join_coll(&mut a.meta, &mut a.elems, b.meta, b.elems, e_parent, ch);
                Fragment::Bag(a)
            }
            (Fragment::Set(mut a), Fragment::Set(b)) => {
                join_coll(&mut a.meta, &mut a.elems, b.meta, b.elems, e_parent, ch);
                Fragment::Set(a)
            }
            (Fragment::Struct(mut a), Fragment::Struct(b)) => {
                let (e, raised) = join_meta(&mut a.meta, b.meta, e_parent, ch);
                if raised {
                    prune_children(&mut a.fields, e.as_ref(), ch);
                }
                join_children(&mut a.fields, b.fields, e.as_ref(), ch);
                Fragment::Struct(a)
            }
            (Fragment::Enum(mut a), Fragment::Enum(b)) => {
                let (e, raised) = join_meta(&mut a.meta, b.meta, e_parent, ch);
                if raised {
                    prune_children(&mut a.payloads, e.as_ref(), ch);
                }
                join_write(&mut a.case, b.case, ch);
                prune_write(&mut a.case, e.as_ref(), ch);
                join_children(&mut a.payloads, b.payloads, e.as_ref(), ch);
                Fragment::Enum(a)
            }
            (Fragment::Map(mut a), Fragment::Map(b)) => {
                let (e, raised) = join_meta(&mut a.meta, b.meta, e_parent, ch);
                ch.of_records(a.entries.noted().on(), |ch| {
                    if raised {
                        a.entries.noted_mut().all();
                        prune_entries(&mut a, e.as_ref(), ch);
                    }
                    join_entries(&mut a, b.entries, e.as_ref(), ch);
                });
                Fragment::Map(a)
            }
            (Fragment::Seq(mut a), Fragment::Seq(mut b)) if a.text == b.text => {
                let bm = std::mem::take(&mut b.meta);
                let (e, raised) = join_meta(&mut a.meta, bm, e_parent, ch);
                ch.of_records(a.noted().on(), |ch| {
                    if raised {
                        a.noted_mut().all();
                        seq::prune_elems(&mut a, e.as_ref(), ch);
                    }
                    seq::join_elems(&mut a, b, e.as_ref(), ch);
                });
                Fragment::Seq(a)
            }
            (a, b) => join_slots(a, b, e_parent, ch),
        };
    }

    /// Drops every write below the effective reset `max(e_parent, own reset)` (§4.2). A nested
    /// reset below `e_parent` is itself dropped.
    pub fn prune(&mut self, e_parent: Option<&Stamp>, ch: &mut Changes) {
        match self {
            Fragment::Register(r) => {
                prune_write(&mut r.reset, e_parent, ch);
                let e = max_opt(e_parent.cloned(), r.reset.clone());
                prune_write(&mut r.write, e.as_ref(), ch);
                drop_implied_reset(r, ch);
            }
            Fragment::Bag(Bag { meta, elems, .. }) | Fragment::Set(Set { meta, elems }) => {
                let e = prune_meta(meta, e_parent, ch);
                ch.of_records(elems.noted().on(), |ch| prune_elems(elems, e.as_ref(), ch));
            }
            Fragment::Struct(s) => {
                let e = prune_meta(&mut s.meta, e_parent, ch);
                prune_children(&mut s.fields, e.as_ref(), ch);
            }
            Fragment::Enum(s) => {
                let e = prune_meta(&mut s.meta, e_parent, ch);
                prune_write(&mut s.case, e.as_ref(), ch);
                prune_children(&mut s.payloads, e.as_ref(), ch);
            }
            Fragment::Map(m) => {
                let e = prune_meta(&mut m.meta, e_parent, ch);
                ch.of_records(m.entries.noted().on(), |ch| prune_entries(m, e.as_ref(), ch));
            }
            Fragment::Seq(s) => {
                let e = prune_meta(&mut s.meta, e_parent, ch);
                ch.of_records(s.noted().on(), |ch| seq::prune_elems(s, e.as_ref(), ch));
            }
            Fragment::Slots(_) => {
                let (reg, slots) = parts(std::mem::take(self));
                *self = prune_slots(reg, slots, e_parent, ch);
            }
        }
    }

    /// Calls `f` on every sequence at any depth, outermost first (set and bag elements are
    /// registers). Only `f` and nested list content drop a cached placement.
    pub(crate) fn seqs_mut(&mut self, f: &mut dyn FnMut(&mut Seq)) {
        match self {
            Fragment::Seq(s) => {
                f(s);
                if s.elems().values().any(|e| matches!(e.content, SeqContent::Frag(_))) {
                    for e in s.elems_mut().values_mut() {
                        if let SeqContent::Frag(x) = &mut e.content {
                            x.seqs_mut(f);
                        }
                    }
                }
            }
            Fragment::Struct(Struct { fields: m, .. }) | Fragment::Enum(Enum { payloads: m, .. }) => m.values_mut().for_each(|x| x.seqs_mut(f)),
            Fragment::Map(m) => m.entries.values_mut().filter_map(|e| e.frag.as_deref_mut()).for_each(|x| x.seqs_mut(f)),
            Fragment::Slots(s) => s.slots.values_mut().for_each(|x| x.seqs_mut(f)),
            Fragment::Register(_) | Fragment::Set(_) | Fragment::Bag(_) => {}
        }
    }

    /// Calls `f` on every value this fragment holds as written where a read looks: register
    /// values, set elements, list items' content, and the keys of map records holding their
    /// creation, at a position written in several encodings its chosen slot's alone (§7 Read; text chars and bag numbers are not values). What a body holds
    /// as written: its writes into another's entry included.
    pub fn each_value(&self, f: &mut dyn FnMut(&Value)) {
        self.values_with(Values::Written, f);
    }

    /// `each_value` of what a read shows (§5): of a set, each distinct live value once (§5.5); of
    /// a map, each key whose live records' join reads
    /// (§5.6), so a record a removal or a later shape at its key hides holds none; of an enum, the
    /// live case's payload alone (§5.4), so one under a reset case holds none; of a list, its
    /// visible elements (§5.7). O(`each_value`)
    /// plus the joins of same-key records.
    pub fn each_read_value(&self, f: &mut dyn FnMut(&Value)) {
        self.values_with(Values::Read, f);
    }

    /// `values` (`All`), `each_value` (`Written`) or `each_read_value` (`Read`): bag
    /// contributions, the keys of map records without their creation and the slots a read does
    /// not choose count only for `All`; hidden map records and enum payloads not for `Read`.
    pub(crate) fn values_with(&self, mode: Values, f: &mut dyn FnMut(&Value)) {
        let all = mode == Values::All;
        match self {
            Fragment::Register(r) => {
                if let Some(w) = &r.write {
                    f(&w.value);
                }
            }
            Fragment::Enum(e) if mode.reads() => {
                if let Some(x) = e.case.as_ref().and_then(|c| e.payloads.get(&c.case)) {
                    x.values_with(mode, f);
                }
            }
            Fragment::Struct(Struct { fields: m, .. }) | Fragment::Enum(Enum { payloads: m, .. }) => m.values().for_each(|x| x.values_with(mode, f)),
            Fragment::Bag(Bag { elems, .. }) if all => elems.values().filter_map(|e| e.frag.as_deref()).for_each(|x| x.values_with(mode, f)),
            Fragment::Bag(_) => {}
            // equal values of several live elements read once, the lowest dot's (§5.5)
            Fragment::Set(s) if mode == Values::Read => {
                let mut seen = std::collections::BTreeSet::new();
                for (_, _, v) in crate::fragment::live_elems(&s.elems) {
                    if !seen.contains(&v) {
                        f(&v);
                        seen.insert(v);
                    }
                }
            }
            Fragment::Set(s) => s.elems.values().filter_map(|e| e.frag.as_deref()).for_each(|x| x.values_with(mode, f)),
            Fragment::Map(m) if mode.reads() => {
                for (k, x) in m.read_records() {
                    if x.read().is_some() {
                        f(k);
                        x.values_with(mode, f);
                    }
                }
            }
            Fragment::Map(m) => {
                for (id, e) in &m.entries {
                    if let Some(k) = id.key().filter(|_| all || e.created.is_some()) {
                        f(k);
                    }
                    if let Some(x) = e.frag.as_deref() {
                        x.values_with(mode, f);
                    }
                }
            }
            Fragment::Seq(s) => {
                // as read, the visible elements alone (§5.7 Live): a write into an element whose
                // creation a reset took holds none
                for e in s.elems().values().filter(|e| !mode.reads() || crate::seq::is_visible(e, s.text)) {
                    if let SeqContent::Frag(x) = &e.content {
                        x.values_with(mode, f);
                    }
                }
            }
            Fragment::Slots(s) if all => {
                if let Some(w) = s.reg.as_ref().and_then(|r| r.write.as_ref()) {
                    f(&w.value);
                }
                s.slots.values().for_each(|x| x.values_with(mode, f));
            }
            Fragment::Slots(_) => match self.chosen_slot() {
                SlotRef::Reg(r) => {
                    if let Some(w) = &r.write {
                        f(&w.value);
                    }
                }
                SlotRef::Frag(x) => x.values_with(mode, f),
            },
        }
    }

    /// Drops the chars of deleted text elements (their winning flag write a delete, §5.7) at any
    /// depth: what the wire carries (§3.3).
    pub(crate) fn drop_deleted_chars(&mut self) {
        self.seqs_mut(&mut |s| {
            for e in s.elems_mut().values_mut() {
                if matches!(e.content, SeqContent::Char(_)) && e.deletes() {
                    e.content = SeqContent::None;
                }
            }
        });
    }

    /// Drops what §5.7 leaves to the node: the creation's char of a text element under a winning
    /// flag write (no read takes it there). Debug checks comparing states.
    #[doc(hidden)]
    pub fn drop_local_chars(&mut self) {
        self.seqs_mut(&mut |s| {
            for e in s.elems_mut().values_mut() {
                if matches!(e.content, SeqContent::Char(_)) && e.win_flag().is_some() {
                    e.content = SeqContent::None;
                }
            }
        });
    }

    /// Drops every cached placement (checks that must not build or follow one).
    #[cfg(debug_assertions)]
    pub(crate) fn drop_caches(&mut self) {
        self.seqs_mut(&mut |s| {
            s.elems_mut();
        });
    }

    /// Own reset; for `Slots` the greatest slot reset (§7).
    pub fn reset(&self) -> Option<Stamp> {
        match self {
            Fragment::Register(r) => r.reset.clone(),
            Fragment::Slots(s) => slots_reset(s.reg.as_ref(), &s.slots, None),
            f => f.meta().and_then(|m| m.reset.clone()),
        }
    }

    pub(crate) fn meta(&self) -> Option<&Meta> {
        match self {
            Fragment::Register(_) | Fragment::Slots(_) => None,
            Fragment::Bag(Bag { meta, .. })
            | Fragment::Set(Set { meta, .. })
            | Fragment::Struct(Struct { meta, .. })
            | Fragment::Enum(Enum { meta, .. })
            | Fragment::Map(Map { meta, .. })
            | Fragment::Seq(Seq { meta, .. }) => Some(meta),
        }
    }

    pub(crate) fn meta_mut(&mut self) -> Option<&mut Meta> {
        match self {
            Fragment::Register(_) | Fragment::Slots(_) => None,
            Fragment::Bag(Bag { meta, .. })
            | Fragment::Set(Set { meta, .. })
            | Fragment::Struct(Struct { meta, .. })
            | Fragment::Enum(Enum { meta, .. })
            | Fragment::Map(Map { meta, .. })
            | Fragment::Seq(Seq { meta, .. }) => Some(meta),
        }
    }

    /// Sets the own reset (a `Slots` slot carrying the position's reset, §7).
    pub(crate) fn set_reset(&mut self, r: Option<Stamp>) {
        match self {
            Fragment::Register(x) => x.reset = r,
            f => {
                if let Some(m) = f.meta_mut() {
                    m.reset = r;
                }
            }
        }
    }

    /// Slots of a `Slots` position, or the fragment itself.
    pub(crate) fn slots(&self) -> Vec<SlotRef<'_>> {
        match self {
            Fragment::Slots(s) => s.reg.iter().map(SlotRef::Reg).chain(s.slots.values().map(SlotRef::Frag)).collect(),
            f => vec![SlotRef::Frag(f)],
        }
    }

    /// The slot of encoding `enc` at this position (§7: ops write into their schema's slot); a
    /// register slot is `SlotRef::Reg`, a plain register's too.
    pub fn slot(&self, enc: Encoding) -> Option<SlotRef<'_>> {
        match self {
            Fragment::Slots(s) if enc == Encoding::Register => s.reg.as_ref().map(SlotRef::Reg),
            Fragment::Slots(s) => s.slots.get(&enc).map(SlotRef::Frag),
            Fragment::Register(r) if enc == Encoding::Register => Some(SlotRef::Reg(r)),
            f if f.encoding() == enc => Some(SlotRef::Frag(f)),
            _ => None,
        }
    }

    /// Presence stamp `written` (§4.3).
    pub fn written(&self) -> Option<Stamp> {
        match self {
            Fragment::Register(r) => reg_written(r),
            Fragment::Slots(_) => self.chosen_slot().written(),
            f => max_opt(f.meta().and_then(|m| m.w.clone()), f.inner_max(true)),
        }
    }

    /// Present iff `written` survives (§4.3); a state is pruned, so iff it exists. Stops at
    /// the first presence-counting write.
    pub fn present(&self) -> bool {
        match self {
            Fragment::Register(r) => reg_written(r).is_some(),
            Fragment::Slots(_) => self.chosen_slot().present(),
            f => f.meta().is_some_and(|m| m.w.is_some()) || f.inner_any(),
        }
    }

    /// Whether it reads anything: `read().is_some()`. Present, an enum without its case and a max or min with no live
    /// contribution read absent all the same (§5.2, §5.4).
    pub(crate) fn reads(&self) -> bool {
        self.present()
            && match self.chosen_slot() {
                SlotRef::Frag(Fragment::Enum(e)) => e.case.is_some(),
                SlotRef::Frag(Fragment::Bag(b)) => read_bag(b).is_some(),
                _ => true,
            }
    }

    /// `inner_max(true).is_some()`, stopping at the first write.
    fn inner_any(&self) -> bool {
        let slot = |m: &SlotRef| m.present() || m.reset().is_some();
        let child = |f: &Fragment| slot(&SlotRef::Frag(f));
        let elems_any = |elems: &Recs<Dot, Elem>| elems.find(|_, e| e.reset.is_some() || e.frag.as_deref().is_some_and(child)).is_some();
        match self {
            Fragment::Register(r) => r.write.is_some(),
            Fragment::Slots(_) => self.slots().iter().any(slot),
            Fragment::Bag(Bag { elems, .. }) | Fragment::Set(Set { elems, .. }) => elems_any(elems),
            Fragment::Struct(s) => s.fields.values().any(child),
            Fragment::Enum(s) => s.case.is_some() || s.payloads.values().any(child),
            Fragment::Map(m) => m.entries.find(|_, e| e.reset.is_some() || e.created.is_some() || e.frag.as_deref().is_some_and(child)).is_some(),
            Fragment::Seq(s) => seq::has_written(s),
        }
    }

    /// Greatest stamp inside (children, elements, case), excluding own reset and `W`. With
    /// `valued`, only presence-counting writes (§4.3).
    pub(crate) fn inner_max(&self, valued: bool) -> Option<Stamp> {
        let slot = |m: &SlotRef| if valued { max_opt(m.written(), m.reset()) } else { m.all_max() };
        let child = |f: &Fragment| slot(&SlotRef::Frag(f));
        let elems_max = |elems: &Recs<Dot, Elem>| elems.values().fold(None, |m, e| max_opt(max_opt(m, e.reset.clone()), e.frag.as_deref().and_then(child)));
        match self {
            Fragment::Register(r) => r.write.as_ref().map(|w| w.stamp.clone()),
            Fragment::Slots(_) => self.slots().iter().fold(None, |x, m| max_opt(x, slot(m))),
            Fragment::Bag(Bag { elems, .. }) | Fragment::Set(Set { elems, .. }) => elems_max(elems),
            Fragment::Struct(s) => s.fields.values().fold(None, |m, f| max_opt(m, child(f))),
            Fragment::Enum(s) => {
                let k = s.case.as_ref().map(|k| k.stamp.clone());
                s.payloads.values().fold(k, |m, f| max_opt(m, child(f)))
            }
            // a record's creation counts (§4.3)
            Fragment::Map(m) => m.entries.values().fold(None, |x, e| {
                max_opt(max_opt(max_opt(x, e.created.clone()), e.reset.clone()), e.frag.as_deref().and_then(child))
            }),
            Fragment::Seq(s) => seq::inner_max(s, valued),
        }
    }

    /// Greatest stamp of anything inside, own reset and `W` included (§7).
    pub(crate) fn all_max(&self) -> Option<Stamp> {
        let w = self.meta().and_then(|m| m.w.clone());
        max_opt(max_opt(self.inner_max(false), self.reset()), w)
    }

    /// No surviving write and no record at any depth (§4.2 Emptiness).
    pub fn is_empty(&self) -> bool {
        // every record holds a write and children are kept only while non-empty, so any child
        // or record means non-empty; only then do the own stamps decide (cheap at any size)
        let no_children = match self {
            Fragment::Register(r) => return r.reset.is_none() && r.write.is_none(),
            Fragment::Bag(Bag { elems, .. }) | Fragment::Set(Set { elems, .. }) => elems.is_empty(),
            Fragment::Struct(s) => s.fields.values().all(Fragment::is_empty),
            Fragment::Enum(s) => s.case.is_none() && s.payloads.values().all(Fragment::is_empty),
            Fragment::Map(m) => m.entries.is_empty(),
            Fragment::Seq(s) => s.held_in_part().is_none() && !seq::has_records(s) && seq::inner_max(s, false).is_none(),
            Fragment::Slots(_) => return self.slots().iter().all(SlotRef::is_empty),
        };
        no_children && self.meta().is_none_or(|m| m.reset.is_none() && m.w.is_none())
    }

    /// The slot a `Slots` position reads as: greatest stamp inside, ties by greater encoding
    /// id (§7 Read); the fragment itself otherwise.
    pub(crate) fn chosen(&self) -> Fragment {
        self.chosen_slot().to_fragment()
    }

    /// `chosen` without cloning the slot.
    pub(crate) fn chosen_slot(&self) -> SlotRef<'_> {
        match self {
            // a lone non-register slot holds the register's embedding, so its greatest
            // stamp is at least the register's and it is chosen without a scan
            Fragment::Slots(s) if s.slots.len() == 1 => s.slots.values().next().map_or(SlotRef::Frag(self), SlotRef::Frag),
            Fragment::Slots(_) => {
                let key = |m: &SlotRef| (m.all_max(), m.encoding());
                let mut best: Option<(SlotRef, _)> = None;
                for m in self.slots() {
                    let k = key(&m);
                    if best.as_ref().is_none_or(|(_, bk)| k >= *bk) {
                        best = Some((m, k));
                    }
                }
                best.map_or(SlotRef::Frag(self), |(m, _)| m)
            }
            Fragment::Register(r) => SlotRef::Reg(r),
            f => SlotRef::Frag(f),
        }
    }

    /// What a delta says alone (a history row): its read, with each entry or list element it
    /// writes into taken as live. A write into another's entry holds no creation and reads as
    /// nothing otherwise (§5.6, §5.7 Live).
    pub fn read_written(&self) -> Option<Value> {
        fn give_creations(f: &mut Fragment) {
            match f {
                Fragment::Slots(s) => s.slots.values_mut().for_each(give_creations),
                Fragment::Struct(s) => s.fields.values_mut().for_each(give_creations),
                Fragment::Enum(e) => e.payloads.values_mut().for_each(give_creations),
                Fragment::Map(m) => {
                    for e in m.entries.values_mut() {
                        if let Some(x) = e.frag.as_deref_mut() {
                            give_creations(x);
                            e.created = e.created.take().or_else(|| x.written());
                        }
                    }
                }
                Fragment::Seq(s) => {
                    for e in s.elems_mut().values_mut() {
                        if let SeqContent::Frag(x) = &mut e.content {
                            give_creations(x);
                            e.created = e.created.take().or_else(|| x.written().map(|w| (w, seq::Anchor::Head)));
                        }
                    }
                }
                Fragment::Register(_) | Fragment::Bag(_) | Fragment::Set(_) => {}
            }
        }
        let mut f = self.clone();
        give_creations(&mut f);
        f.read()
    }

    /// The read (§4.4, §5); `None` is absent.
    pub fn read(&self) -> Option<Value> {
        if !self.present() {
            return None;
        }
        match self {
            Fragment::Slots(_) => self.chosen_slot().read(),
            Fragment::Register(r) => r.write.as_ref().map(|w| w.value.clone()),
            Fragment::Bag(b) => read_bag(b),
            Fragment::Struct(s) => Some(Value::Map(
                s.fields.iter().filter_map(|(k, f)| Some((Value::Int(i64::try_from(*k).ok()?), f.read()?))).collect(),
            )),
            Fragment::Enum(s) => {
                let id = s.case.as_ref()?.case;
                Some(Value::Enum(id, s.payloads.get(&id).and_then(|f| f.read()).map(Box::new)))
            }
            Fragment::Set(s) => {
                // `collect` keeps the last of equal values, so backwards: of equal links, the lowest
                // live dot's (§5.5).
                let live: Vec<Value> = crate::fragment::live_elems(&s.elems).map(|(_, _, v)| v).collect();
                Some(Value::Set(live.into_iter().rev().collect()))
            }
            Fragment::Map(m) => Some(Value::Map(m.read_records().into_iter().filter_map(|(k, f)| Some((k.clone(), f.read()?))).collect())),
            Fragment::Seq(s) => seq::read(s),
        }
    }
}

/// Which values `Fragment::values_with` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Values {
    /// Every value held (`values`).
    All,
    /// As written where a read looks (`each_value`).
    Written,
    /// As a read shows them (`each_read_value`).
    Read,
    /// `Read`, but a set's equal live values once per element: a reach holds a set's elements
    /// apart, equal values without references (which a reach need not hold together) included
    /// (`tests_model::reach_holds_the_change`).
    #[cfg(test)]
    ReadEach,
}

impl Values {
    /// Whether these are values as read (`Read`, `ReadEach`).
    fn reads(self) -> bool {
        !matches!(self, Values::All | Values::Written)
    }
}

/// A slot of a position: the register slot (a plain register too) or another fragment.
#[derive(Clone, Copy, Debug)]
pub enum SlotRef<'a> {
    Reg(&'a Register),
    Frag(&'a Fragment),
}

impl SlotRef<'_> {
    /// `r` on a register slot (not wrapped in a cloned `Fragment`: `Slots` reads call these per
    /// slot), `f` on another slot.
    fn by<T>(&self, r: impl FnOnce(&Register) -> T, f: impl FnOnce(&Fragment) -> T) -> T {
        match self {
            SlotRef::Reg(x) => r(x),
            SlotRef::Frag(x) => f(x),
        }
    }
    fn written(&self) -> Option<Stamp> {
        self.by(reg_written, Fragment::written)
    }
    fn present(&self) -> bool {
        self.by(|r| reg_written(r).is_some(), Fragment::present)
    }
    pub fn reset(&self) -> Option<Stamp> {
        self.by(|r| r.reset.clone(), Fragment::reset)
    }
    fn all_max(&self) -> Option<Stamp> {
        self.by(|r| max_opt(r.write.as_ref().map(|w| w.stamp.clone()), r.reset.clone()), Fragment::all_max)
    }
    fn encoding(&self) -> Encoding {
        self.by(|_| Encoding::Register, Fragment::encoding)
    }
    fn is_empty(&self) -> bool {
        self.by(|r| r.reset.is_none() && r.write.is_none(), Fragment::is_empty)
    }
    fn read(&self) -> Option<Value> {
        self.by(|r| r.write.as_ref().map(|w| w.value.clone()), Fragment::read)
    }
    pub fn to_fragment(self) -> Fragment {
        match self {
            SlotRef::Reg(r) => Fragment::Register((*r).clone()),
            SlotRef::Frag(x) => (*x).clone(),
        }
    }
}

fn reg_written(r: &Register) -> Option<Stamp> {
    r.write.as_ref().map(|w| w.stamp.clone())
}

/// A register's reset below its own write is implied by the write, which resets everything older
/// at the position (§5.1, §7), so it goes.
fn drop_implied_reset(r: &mut Register, ch: &mut Changes) {
    if let (Some(w), Some(x)) = (r.write.as_ref(), r.reset.as_ref())
        && w.stamp > *x
    {
        ch.touch();
        r.reset = None;
    }
}

/// The effective reset of a position with register slot `reg` and `slots` under `e_parent`:
/// the greatest of them (§7).
fn slots_reset(reg: Option<&Register>, slots: &BTreeMap<Encoding, Fragment>, e_parent: Option<&Stamp>) -> Option<Stamp> {
    reg.map(|r| r.reset.clone()).into_iter().chain(slots.values().map(Fragment::reset)).fold(e_parent.cloned(), max_opt)
}

/// `join_into` of two registers.
fn join_regs(a: Register, b: Register, ch: &mut Changes) -> Register {
    let mut f = Fragment::Register(a);
    f.join_into(Fragment::Register(b), None, ch);
    match f {
        Fragment::Register(r) => r,
        _ => Register::default(),
    }
}

/// Join across encodings (§7): pointwise per encoding, the register slot embedded into every
/// other slot, then one effective reset for the position. Into a `Slots` state whose register
/// and effective reset the join leaves as they are (the common join: sequence writes), only the
/// slots `b` carries are joined, under that reset; else the whole position is re-embedded and
/// pruned.
fn join_slots(a: Fragment, b: Fragment, e_parent: Option<&Stamp>, ch: &mut Changes) -> Fragment {
    #[cfg(debug_assertions)]
    let whole = (matches!(a, Fragment::Slots(_)) && !ch.raw && !CHECKING.get()).then(|| {
        // the positions below are checked by the join itself: here too, each level would double the work
        CHECKING.set(true);
        let f = join_slots_whole(uncached(&a), b.clone(), e_parent, &mut Changes::new());
        CHECKING.set(false);
        f
    });
    let Fragment::Slots(sa) = a else { return join_slots_whole(a, b, e_parent, ch) };
    let Some(e) = kept_reset(&sa, &b, e_parent) else { return join_slots_whole(Fragment::Slots(sa), b, e_parent, ch) };
    let f = join_slots_kept(sa, b, e.as_ref(), ch);
    #[cfg(debug_assertions)]
    if let Some(whole) = whole {
        debug_assert!(f == whole, "incremental slots join differs from a whole pass");
    }
    f
}

#[cfg(debug_assertions)]
thread_local! {
    /// The whole pass of `join_slots`' check runs on this thread.
    static CHECKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A copy of `f` without cached placements at any depth (a check that must never build one).
#[cfg(debug_assertions)]
fn uncached(f: &Fragment) -> Fragment {
    let mut f = f.clone();
    f.drop_caches();
    f
}

/// The effective reset `E` of `Slots` state `sa` when joining `b` leaves its register and `E` as
/// they are and `b` writes no slot's `W`; `None` when the position must be re-embedded and pruned
/// whole.
fn kept_reset(sa: &Slots, b: &Fragment, e_parent: Option<&Stamp>) -> Option<Option<Stamp>> {
    let e = slots_reset(sa.reg.as_ref(), &sa.slots, e_parent);
    let raises = |x: Option<Stamp>| x.is_some_and(|x| e.as_ref().is_none_or(|e| x > *e));
    let moves = |f: &Fragment| raises(f.reset()) || f.meta().is_some_and(|m| m.w.is_some());
    let keeps = match b {
        Fragment::Register(rb) => sa.reg.as_ref().is_some_and(|ra| reg_absorbs(ra, rb)),
        Fragment::Slots(sb) => sb.reg.as_ref().is_none_or(|rb| sa.reg.as_ref().is_some_and(|ra| reg_absorbs(ra, rb))) && !sb.slots.values().any(moves),
        f => !moves(f),
    };
    keeps.then_some(e)
}

/// The incremental join of `join_slots` under `kept_reset`'s `e`. A `Slots` state's slots
/// already hold its register's embedding and are pruned under `e`; with the register and `e`
/// staying, joining `b`'s slots under `e` (a new one with the embedding) keeps that, and a
/// joined slot still adds something to the embedding.
fn join_slots_kept(mut sa: Slots, b: Fragment, e: Option<&Stamp>, ch: &mut Changes) -> Fragment {
    let (rb, mb) = parts(b);
    if let (Some(ra), Some(rb)) = (sa.reg.as_mut(), rb) {
        // the state's write wins or ties: only the loser's death and nothing else
        *ra = join_regs(std::mem::take(ra), rb, ch);
    }
    for (k, mut fb) in mb {
        if let Some(r) = sa.reg.as_ref() {
            // `fb` is the other side's: what joins of it reports a change
            fit_embedding(&mut fb, r);
        }
        match sa.slots.get_mut(&k) {
            Some(fa) => fa.join_into(fb, e, ch),
            None => {
                let mut f = fb;
                f.prune(e, ch);
                if let Some(x) = sa.reg.as_ref().and_then(|r| embed(r, k)) {
                    f.join_into(x, e, ch);
                }
                if !f.is_empty() && !sa.reg.as_ref().is_some_and(|r| below_embedding(&f, r)) {
                    ch.touch();
                    sa.slots.insert(k, f);
                }
            }
        }
    }
    Fragment::Slots(sa)
}

/// Whether joining register `b` into `a` leaves `a` as it is: no greater reset, no greater write
/// and no value `a`'s copy of the same write lacks (§4.7).
fn reg_absorbs(a: &Register, b: &Register) -> bool {
    b.reset.as_ref().is_none_or(|x| a.reset.as_ref().is_some_and(|y| x <= y) || a.write.as_ref().is_some_and(|w| *x < w.stamp))
        && b.write.as_ref().is_none_or(|bw| a.write.as_ref().is_some_and(|aw| bw.stamp < aw.stamp || (bw.stamp == aw.stamp && aw.copy_cmp(bw) != Ordering::Less)))
}

/// `join_slots` over the whole position.
fn join_slots_whole(a: Fragment, b: Fragment, e_parent: Option<&Stamp>, ch: &mut Changes) -> Fragment {
    let (ra, mut ma) = parts(a);
    let (rb, mb) = parts(b);
    let reg = match (ra, rb) {
        (x, None) => x,
        (None, Some(y)) => {
            // the other side's register lands (an empty one is dropped in `assemble`)
            if !Fragment::Register(y.clone()).is_empty() {
                ch.touch();
            }
            Some(y)
        }
        (Some(x), Some(y)) => Some(join_regs(x, y, ch)),
    };
    for (k, fb) in mb {
        match ma.get_mut(&k) {
            Some(fa) => fa.join_into(fb, None, ch),
            None => {
                ch.touch();
                ma.insert(k, fb);
            }
        }
    }
    prune_slots(reg, ma, e_parent, ch)
}

/// Makes slot `f`'s copies of register `r`'s write (writes at the stamps of its embedding: a text
/// slot's `Derived` creations and chars, a bag's contribution) equal its embedding (§7): a copy
/// of the write with another value goes, and the embedding is joined in after. Copies are told by
/// stamp, as everywhere: a write of the dot under another stamp is its own, and a greater write
/// or reset that beats `s` beats every copy too, so the result does not depend on whether `s`
/// arrived before it was beaten. Whether it changed `f`.
fn fit_embedding(f: &mut Fragment, r: &Register) -> bool {
    match f {
        Fragment::Seq(x) => seq::fit_embedding(x, r),
        Fragment::Bag(b) => {
            let Some(w) = &r.write else { return false };
            if let Some(Fragment::Register(x)) = b.elems.get_mut(&w.stamp.dot).and_then(|el| el.frag.as_deref_mut())
                && x.write.as_ref().is_some_and(|y| y.stamp == w.stamp && *y != *w)
            {
                x.write = Some(w.clone());
                return true;
            }
            false
        }
        _ => false,
    }
}

/// Prunes a position's slots under its one effective reset (an own reset below it goes,
/// §4.2, §7) and its one presence write (a slot's `W` below another's goes), and assembles the
/// canonical form.
pub(crate) fn prune_slots(reg: Option<Register>, slots: BTreeMap<Encoding, Fragment>, e_parent: Option<&Stamp>, ch: &mut Changes) -> Fragment {
    // every slot holds the register's embedding, whatever path the slots came by (a
    // received snapshot's `Slots` included)
    let mut slots = slots;
    if let Some(r) = &reg {
        for (k, f) in slots.iter_mut() {
            if fit_embedding(f, r) {
                ch.touch();
            }
            if let Some(e) = embed(r, *k) {
                f.join_into(e, None, ch);
            }
        }
    }
    let e = slots_reset(reg.as_ref(), &slots, e_parent);
    let fix = |mut f: Fragment, ch: &mut Changes| {
        f.prune(e.as_ref(), ch);
        f
    };
    let reg = reg.and_then(|r| match fix(Fragment::Register(r), ch) {
        Fragment::Register(r) => Some(r),
        _ => None,
    });
    let mut slots: BTreeMap<Encoding, Fragment> = slots.into_iter().map(|(k, f)| (k, fix(f, ch))).collect();
    // one presence write per position (§7): a slot's `W` below another slot's goes
    let w = slots.values().filter_map(|f| f.meta()?.w.clone()).max();
    for m in slots.values_mut().filter_map(Fragment::meta_mut) {
        prune_write(&mut m.w, w.as_ref(), ch);
    }
    assemble(reg, slots)
}

/// §5.2 order for max/min: ints by value; anything involving a float by IEEE 754 totalOrder.
fn num_cmp(a: &Value, b: &Value) -> Ordering {
    let f = |v: &Value| match v {
        Value::Int(i) => *i as f64,
        Value::Float(x) => x.get(),
        _ => f64::NAN,
    };
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x.cmp(y),
        _ => f(a).total_cmp(&f(b)),
    }
}

/// §5.2 read: counter sums (ints exactly, clamped; floats in dot order), max/min the extreme
/// with the lowest dot among equals. Non-numbers are ignored.
fn read_bag(b: &Bag) -> Option<Value> {
    let vals = b.elems.values().filter_map(|e| e.frag.as_ref()?.read()).filter(|v| matches!(v, Value::Int(_) | Value::Float(_)));
    match b.kind {
        BagKind::Counter => {
            let (mut si, mut sf, mut is_f) = (0i128, 0f64, false);
            for v in vals {
                match v {
                    Value::Int(i) => si = si.saturating_add(i128::from(i)),
                    Value::Float(x) => {
                        is_f = true;
                        sf += x.get();
                    }
                    _ => {}
                }
            }
            let si = si.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
            Some(if is_f { Value::Float(Float::new(sf + si as f64)) } else { Value::Int(si) })
        }
        BagKind::Max | BagKind::Min => {
            let max = b.kind == BagKind::Max;
            vals.reduce(|a, x| {
                let o = num_cmp(&a, &x);
                if (max && o.is_lt()) || (!max && o.is_gt()) { x } else { a }
            })
        }
    }
}
