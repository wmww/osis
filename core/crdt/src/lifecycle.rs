//! Expiry (gone writes, spec/crdt.md §4.7) and un-merge (§4.6): removing writes by origin
//! dot, and whether that may be done in place.

use crate::recs::Recs;
use crate::changes::Changes;
use crate::fragment::{Bag, Eid, Elem, Entry, Enum, Fragment, Map, Meta, Register, Set, Slots, Struct};
use crate::error::Error;
use crate::paging::Step;
use crate::seq::{self, Seq, SeqContent, SeqElem};
use crate::stamp::{Dot, Stamp};
use std::borrow::Cow;
use std::collections::BTreeMap;

impl Fragment {
    /// Removes the writes `gone` owns (expired, purged: §4.7), every write of their dots (resets,
    /// flags, positions and creations too), and gives canonical form: `remove_writes`, then prune.
    /// What a node applies to every body it holds and every copy arriving. Removing writes does
    /// not commute with join (what one superseded is back only from a body), so on a state it
    /// equals the join of the bodies so changed only where none superseded a write a body holds
    /// (§4.8 Revival). `gone` is asked about origin dots (never `Derived`).
    pub fn remove_gone(&mut self, gone: &dyn Fn(&Dot) -> bool) {
        self.remove_writes(gone);
        self.prune(None, &mut Changes::new());
    }

    /// `remove_gone` from a state, where the body `at` that held those writes holds them: nothing else of it is looked at, so of a
    /// state held in part what `reach_out` of `at` asks for is enough. What it changed.
    pub fn remove_gone_at(&mut self, at: &Fragment, gone: &dyn Fn(&Dot) -> bool) -> Changes {
        let mut ch = Changes::new();
        self.gone_at(at, gone, &mut ch);
        ch
    }

    fn gone_at(&mut self, at: &Fragment, gone: &dyn Fn(&Dot) -> bool, ch: &mut Changes) {
        if self.encoding() != at.encoding() || matches!(self, Fragment::Register(_) | Fragment::Slots(_)) {
            self.remove_gone(gone);
            return ch.touch();
        }
        let go = |s: &mut Option<Stamp>, ch: &mut Changes| {
            if s.take_if(|s| gone(s.dot.origin())).is_some() {
                ch.touch();
            }
        };
        if let Some(m) = self.meta_mut() {
            go(&mut m.reset, ch);
            go(&mut m.w, ch);
        }
        let children = |s: &mut BTreeMap<u64, Fragment>, d: &BTreeMap<u64, Fragment>, ch: &mut Changes| {
            for (k, x) in d {
                if let Some(f) = s.get_mut(k) {
                    f.gone_at(x, gone, ch);
                    if f.is_empty() {
                        s.remove(k);
                    }
                }
            }
        };
        match (self, at) {
            (Fragment::Struct(s), Fragment::Struct(d)) => children(&mut s.fields, &d.fields, ch),
            (Fragment::Enum(s), Fragment::Enum(d)) => {
                if s.case.take_if(|c| gone(c.stamp.dot.origin())).is_some() {
                    ch.touch();
                }
                children(&mut s.payloads, &d.payloads, ch);
            }
            (Fragment::Set(Set { elems: s, .. }), Fragment::Set(Set { elems: d, .. })) | (Fragment::Bag(Bag { elems: s, .. }), Fragment::Bag(Bag { elems: d, .. })) => ch.of_records(s.noting().on(), |ch| {
                for k in d.keys() {
                    if let Some(e) = s.get_mut(k) {
                        ch.touch();
                        remove_writes_elem(e, gone);
                        if !e.holds() {
                            s.remove(k);
                        }
                    }
                }
            }),
            (Fragment::Map(s), Fragment::Map(d)) => ch.of_records(s.entries.noting().on(), |ch| {
                let dots: std::collections::BTreeSet<&Dot> = d.entries.keys().map(|id| &id.dot).collect();
                for dot in dots {
                    let ids: Vec<Eid> = s.of_dot(dot).map(|(id, _)| id.clone()).collect();
                    // (several are one entry, and were loaded whole)
                    let alone = ids.len() == 1 && d.of_dot(dot).count() == 1;
                    let mut recs: Vec<(Eid, Entry)> = ids.into_iter().filter_map(|id| s.entries.remove(&id).map(|e| (id, e))).collect();
                    for (id, e) in &mut recs {
                        match d.entries.get(id) {
                            Some(x) if alone => {
                                go(&mut e.reset, ch);
                                go(&mut e.created, ch);
                                if let (Some(f), Some(x)) = (&mut e.frag, &x.frag) {
                                    f.gone_at(x, gone, ch);
                                }
                                e.frag.take_if(|f| f.is_empty());
                            }
                            _ => {
                                e.remove_writes(dot, gone);
                                ch.touch();
                            }
                        }
                    }
                    if !alone {
                        crate::state::prune_dot(&mut recs, None, ch);
                    }
                    s.entries.extend(recs.into_iter().filter(|(_, e)| e.holds()));
                }
            }),
            (Fragment::Seq(s), Fragment::Seq(d)) => ch.of_records(s.noting().on(), |ch| {
                ch.touch();
                seq::remove_gone_at(s, d, gone);
            }),
            _ => {}
        }
    }

    /// Holds every sequence at any depth as maximal range records (`seq_span::coalesce`): a
    /// deleted element then costs about what the wire holds, not a record. Changes no read
    /// nor equality. For a state held whole: a state laid out in pages keeps its records within
    /// their pages.
    pub fn compact(&mut self) {
        self.seqs_mut(&mut |s| {
            let elems = std::mem::take(s.elems_mut());
            *s.elems_mut() = crate::seq_span::coalesce(elems);
        });
    }

    /// Keeps of this fragment the writes some of `js` holds a copy of, at the same position and stamp, or those none
    /// does (`Keep`): how the records of a map dot share their writes (§5.6, `state::settle_dot`). The result is for a
    /// prune, which gives it canonical form, or a filter itself.
    ///
    /// A `Slots` position's writes are its register slot's and each slot's own: a slot's
    /// embedding of the register is the register's writes (§7), so it is left out here and
    /// stays or goes with them (a prune embeds them again).
    pub(crate) fn filter_by(&mut self, js: &[&Fragment], keep: Keep) {
        let Fragment::Slots(Slots { reg, slots }) = self else { return self.filter_slot(js, keep) };
        for (k, f) in slots.iter_mut() {
            if let Some(e) = reg.as_ref().and_then(|r| embedding(r, *k)) {
                f.filter_slot(&[&e], Keep::NotHeld);
            }
            f.filter_slot(js, keep);
        }
        if let Some(r) = reg {
            let mut f = Fragment::Register(std::mem::take(r));
            f.filter_slot(js, keep);
            if let Fragment::Register(x) = f {
                *r = x;
            }
        }
    }

    /// `filter_by` of one slot, against the slot of its encoding in each of `js` or else the embedding of its
    /// register (§7).
    fn filter_slot(&mut self, js: &[&Fragment], keep: Keep) {
        let enc = self.encoding();
        let ts: Vec<Cow<'_, Fragment>> = js
            .iter()
            .filter_map(|j| match j.slot(enc) {
                Some(crate::SlotRef::Frag(t)) => Some(Cow::Borrowed(t)),
                Some(t) => Some(Cow::Owned(t.to_fragment())),
                None => match j {
                    Fragment::Register(r) | Fragment::Slots(Slots { reg: Some(r), .. }) => embedding(r, enc).map(Cow::Owned),
                    _ => None,
                },
            })
            .collect();
        /// Whether write `w` stays: one of `theirs` is a copy of it.
        fn stays<W: PartialEq>(keep: Keep, w: Option<&W>, mut theirs: impl Iterator<Item = Option<W>>) -> bool {
            keep.stays(w.is_some_and(|w| theirs.any(|t| t.as_ref() == Some(w))))
        }
        fn sub(f: &mut Option<Box<Fragment>>, ts: &[&Fragment], keep: Keep) {
            if let Some(x) = f {
                x.filter_by(ts, keep);
                if x.is_empty() {
                    *f = None;
                }
            }
        }
        fn elems(es: &mut Recs<Dot, Elem>, ts: &[&Recs<Dot, Elem>], keep: Keep) {
            es.retain(|d, el| {
                let ts: Vec<&Elem> = ts.iter().filter_map(|t| t.get(d)).collect();
                if !stays(keep, el.reset.as_ref(), ts.iter().map(|t| t.reset.clone())) {
                    el.reset = None;
                }
                sub(&mut el.frag, &ts.iter().filter_map(|t| t.frag.as_deref()).collect::<Vec<_>>(), keep);
                el.holds()
            });
        }
        fn children(c: &mut BTreeMap<u64, Fragment>, ts: &[&BTreeMap<u64, Fragment>], keep: Keep) {
            c.retain(|k, f| {
                f.filter_by(&ts.iter().filter_map(|t| t.get(k)).collect::<Vec<_>>(), keep);
                !f.is_empty()
            });
        }
        /// What `f` takes of each of `ts`, all of one encoding.
        fn each<'t, T: ?Sized>(ts: &'t [Cow<'_, Fragment>], f: impl Fn(&'t Fragment) -> Option<&'t T>) -> Vec<&'t T> {
            ts.iter().filter_map(|t| f(t)).collect()
        }
        if let Some(m) = self.meta_mut() {
            let metas = || ts.iter().filter_map(|t| t.meta());
            if !stays(keep, m.reset.as_ref(), metas().map(|t| t.reset.clone())) {
                m.reset = None;
            }
            if !stays(keep, m.w.as_ref(), metas().map(|t| t.w.clone())) {
                m.w = None;
            }
        }
        match &mut *self {
            Fragment::Register(r) => {
                let rs = each(&ts, |t| if let Fragment::Register(x) = t { Some(x) } else { None });
                if !stays(keep, r.reset.as_ref(), rs.iter().map(|t| t.reset.clone())) {
                    r.reset = None;
                }
                if !stays(keep, r.write.as_ref().map(|w| &w.stamp), rs.iter().map(|t| t.write.as_ref().map(|w| w.stamp.clone()))) {
                    r.write = None;
                }
            }
            Fragment::Bag(Bag { elems: es, .. }) | Fragment::Set(crate::fragment::Set { elems: es, .. }) => {
                elems(es, &each(&ts, |t| if let Fragment::Bag(Bag { elems, .. }) | Fragment::Set(crate::fragment::Set { elems, .. }) = t { Some(elems) } else { None }), keep)
            }
            Fragment::Struct(a) => children(&mut a.fields, &each(&ts, |t| if let Fragment::Struct(x) = t { Some(&x.fields) } else { None }), keep),
            Fragment::Enum(a) => {
                let es = each(&ts, |t| if let Fragment::Enum(x) = t { Some(x) } else { None });
                if !stays(keep, a.case.as_ref().map(|c| &c.stamp), es.iter().map(|t| t.case.as_ref().map(|c| c.stamp.clone()))) {
                    a.case = None;
                }
                children(&mut a.payloads, &es.iter().map(|t| &t.payloads).collect::<Vec<_>>(), keep);
            }
            Fragment::Map(a) => {
                let ms = each(&ts, |t| if let Fragment::Map(x) = t { Some(x) } else { None });
                // a map entry is its dot, whichever of the dot's records holds a copy (§4.8 Which write); entries come
                // dot by dot
                let mut at: Option<(Dot, Vec<&Entry>)> = None;
                a.entries.retain(|id, en| {
                    if at.as_ref().is_none_or(|(d, _)| *d != id.dot) {
                        at = Some((id.dot.clone(), ms.iter().flat_map(|m| m.of_dot(&id.dot)).map(|(_, en)| en).collect()));
                    }
                    let recs = at.as_ref().map_or(&[][..], |x| &x.1);
                    if !stays(keep, en.reset.as_ref(), recs.iter().map(|t| t.reset.clone())) {
                        en.reset = None;
                    }
                    if !stays(keep, en.created.as_ref(), recs.iter().map(|t| t.created.clone())) {
                        en.created = None;
                    }
                    sub(&mut en.frag, &recs.iter().filter_map(|t| t.frag.as_deref()).collect::<Vec<_>>(), keep);
                    en.holds()
                });
                a.reindex();
            }
            Fragment::Seq(a) => seq::filter_by(a, &each(&ts, |t| if let Fragment::Seq(x) = t { Some(x) } else { None }), keep),
            Fragment::Slots(_) => {}
        }
    }

    /// The writes of a compacting writer's sweep (spec/crdt.md §4.8, spec/sync-compaction.md §1): a reset at
    /// `r` of each map entry and list element that is not live, holds a write, and whose creation
    /// is dead (removal is final), so that it dies and its bytes go; for text, a delete at `r` of
    /// each element whose creation is dead holding an undelete's char. A creation is dead when the
    /// record has a reset of its own (a removal is written above the creation it removes), or when
    /// no creation of it is held though `reflected` says the state reflects the delta that wrote
    /// it: a reset pruned it. A record lacking its creation otherwise may still show (the creation
    /// may arrive, or turn valid), and one holding it does not hold it dead. Below a record it resets nothing more (that reset
    /// takes it all). An enum's payloads of a case not current are no such thing: any case write
    /// stamped between the enum's reset and theirs shows them. Not for role aspects (a
    /// removal there names its key).
    pub fn sweep(&self, r: &Stamp, reflected: &dyn Fn(&Dot) -> bool) -> Option<Fragment> {
        let mut cx = SweepCx { r, reflected, view: None, path: Vec::new() };
        self.sweep_in(&mut cx).unwrap_or_default()
    }

    /// The sweep of this fragment at `cx.path`: where `cx` reads a stored paged state
    /// (`sweep_paged`), a paged collection there is swept page by page.
    fn sweep_in(&self, cx: &mut SweepCx) -> Result<Option<Fragment>, Error> {
        if let Some(v) = cx.view.as_deref_mut()
            && v.paths.below(&cx.path).is_some_and(|p| p.here)
        {
            let path = cx.path.clone();
            let mut out: Option<Fragment> = None;
            for i in 0..v.pages(&path)? {
                let page = cx.view.as_deref_mut().ok_or(Error::Mismatch("a paged sweep"))?.page(&path, i)?;
                if let Some(x) = page.sweep_here(cx)? {
                    match out.as_mut() {
                        Some(o) => {
                            o.join(x);
                        }
                        None => out = Some(x),
                    }
                }
            }
            return Ok(out);
        }
        self.sweep_here(cx)
    }

    /// `sweep_in` of this fragment's own elements and fields.
    fn sweep_here(&self, cx: &mut SweepCx) -> Result<Option<Fragment>, Error> {
        let (r, reflected) = (cx.r, cx.reflected);
        Ok(match self {
            Fragment::Register(_) | Fragment::Bag(_) | Fragment::Set(_) => None,
            Fragment::Slots(_) => self.chosen().sweep_in(cx)?,
            Fragment::Struct(s) => {
                let mut fields = BTreeMap::new();
                for (k, f) in &s.fields {
                    if let Some(x) = cx.below(Step::Field(*k), |cx| f.sweep_in(cx))? {
                        fields.insert(*k, x);
                    }
                }
                (!fields.is_empty()).then(|| Fragment::Struct(Struct { meta: Meta::default(), fields }))
            }
            Fragment::Enum(e) => {
                let mut payloads = BTreeMap::new();
                for (k, f) in &e.payloads {
                    if let Some(x) = cx.below(Step::Case(*k), |cx| f.sweep_in(cx))? {
                        payloads.insert(*k, x);
                    }
                }
                (!payloads.is_empty()).then(|| Fragment::Enum(Enum { meta: Meta::default(), case: None, payloads }))
            }
            Fragment::Map(m) => {
                let mut entries = BTreeMap::new();
                for id in m.entries.keys() {
                    // a record whose content is paged reads present while a paged collection
                    // below it keeps an element (`View` grafts it in empty)
                    let paged = |cx: &mut SweepCx| cx.kept_below(&Step::Entry(id.clone()));
                    let live = |cx: &mut SweepCx| -> Result<bool, Error> { Ok(m.is_live(id) || (id.key.is_some() && m.entries.get(id).is_some_and(|e| e.created.is_some()) && paged(cx)?)) };
                    if live(cx)? {
                        if let Some(f) = m.record_frag(id)
                            && let Some(inner) = cx.below(Step::Entry(id.clone()), |cx| f.sweep_in(cx))?
                        {
                            entries.insert(id.clone(), Entry { frag: Some(Box::new(inner)), ..Entry::default() });
                        }
                    } else if id.key.is_some() {
                        let recs = || m.of_dot(&id.dot);
                        // a key a record repeats goes with any write
                        let mut holds = recs().any(|(_, x)| x.frag.as_deref().is_some_and(|f| f.all_max().is_some()));
                        for (i, _) in recs() {
                            holds = holds || cx.kept_below(&Step::Entry(i.clone()))?;
                        }
                        let dead = || recs().any(|(_, x)| x.reset.is_some()) || (recs().all(|(_, x)| x.created.is_none()) && reflected(&id.dot));
                        let mut any_live = false;
                        for (i, _) in recs() {
                            any_live = any_live || m.is_live(i) || (i.key.is_some() && m.entries.get(i).is_some_and(|e| e.created.is_some()) && cx.kept_below(&Step::Entry(i.clone()))?);
                        }
                        if holds && !any_live && dead() {
                            entries.insert(Eid::erased(id.dot.clone()), Entry::tomb(r));
                        }
                    }
                }
                // live records of one dot under several keys: prune puts each write in one
                // record (§5.6)
                (!entries.is_empty()).then(|| {
                    let mut out = Fragment::Map(Map::new(Meta::default(), entries.into()));
                    out.prune(None, &mut Changes::new());
                    out
                })
            }
            Fragment::Seq(s) if s.text => {
                let mut out = Seq::empty(true);
                for (d, el) in s.elems() {
                    // an undelete's char under a creation a reset pruned: the element never shows
                    // again (§5.7), and a delete beats the undelete
                    if el.created.is_none() && el.undel.is_some() && (0..el.span).all(|i| reflected(&Dot::new(d.src.clone(), d.ctr + i))) {
                        out.elems_mut().insert(d.clone(), SeqElem { deleted: Some((r.clone(), true)), span: el.span, ..SeqElem::bare() });
                    }
                }
                (!out.elems().is_empty()).then_some(Fragment::Seq(out))
            }
            Fragment::Seq(s) => {
                let mut out = Seq::empty(false);
                for (d, el) in s.elems() {
                    let SeqContent::Frag(f) = &el.content else { continue };
                    if seq::is_visible(el, false) {
                        // a list element's content is never paged (notes/engine-paged.md)
                        let swept = f.sweep_in(&mut SweepCx { r, reflected, view: None, path: Vec::new() })?;
                        if let Some(inner) = swept {
                            out.elems_mut().insert(d.clone(), SeqElem { content: SeqContent::Frag(Box::new(inner)), ..SeqElem::bare() });
                        }
                    } else if f.written().is_some() && (el.reset().is_some() || (el.created.is_none() && reflected(d))) {
                        out.elems_mut().insert(d.clone(), SeqElem { deleted: Some((r.clone(), true)), ..SeqElem::bare() });
                    }
                }
                (!out.elems().is_empty()).then_some(Fragment::Seq(out))
            }
        })
    }

    /// Removes exactly the writes whose origin dot (`Derived` dots: the underlying dot) matches
    /// `pred`, element and entry creations included, from one body: un-merge (spec/crdt.md §4.6,
    /// defined per body; others' writes nested in a record a matching dot created stay), what an
    /// invalid snapshot body or a snapshot turned invalid gave (spec/validity.md §2.4), or a
    /// snapshot's copies of writes played elsewhere. A record left with no write goes. The result
    /// is for a join or a `prune`, which give it canonical form (it may keep a map entry holding
    /// only its creation, and a `Slots` position without its register's embedding).
    pub fn remove_writes(&mut self, pred: &dyn Fn(&Dot) -> bool) {
        let bad = |s: &Option<Stamp>| s.as_ref().is_some_and(|s| pred(s.dot.origin()));
        match self {
            Fragment::Slots(_) => {
                // in place, not re-joined: a join would prune the creations kept below (a map
                // entry holding only its creation); the consumer's join or prune embeds and
                // prunes (§7)
                let Fragment::Slots(Slots { reg, slots }) = std::mem::take(self) else { return };
                let reg = reg.map(|mut r| {
                    remove_reg_writes(&mut r, pred);
                    r
                });
                let slots = slots.into_iter().map(|(k, mut f)| {
                    f.remove_writes(pred);
                    (k, f)
                });
                *self = crate::state::assemble(reg, slots.collect());
                return;
            }
            Fragment::Register(r) => remove_reg_writes(r, pred),
            _ => {}
        }
        if let Some(m) = self.meta_mut() {
            if bad(&m.reset) {
                m.reset = None;
            }
            if bad(&m.w) {
                m.w = None;
            }
        }
        match self {
            Fragment::Bag(Bag { elems, .. }) => remove_writes_elems(elems, pred),
            Fragment::Set(x) => remove_writes_elems(&mut x.elems, pred),
            Fragment::Struct(s) => s.fields.retain(|_, f| {
                f.remove_writes(pred);
                !f.is_empty()
            }),
            Fragment::Enum(e) => {
                if e.case.as_ref().is_some_and(|c| pred(c.stamp.dot.origin())) {
                    e.case = None;
                }
                e.payloads.retain(|_, f| {
                    f.remove_writes(pred);
                    !f.is_empty()
                });
            }
            // an entry's creation whose own dot stays is kept, though nothing else is left in
            // it: a write of its own (§5.6)
            Fragment::Map(Map { entries, .. }) => entries.retain(|id, en| {
                en.remove_writes(&id.dot, pred);
                en.holds()
            }),
            Fragment::Seq(s) => seq::remove_writes(s, pred),
            Fragment::Register(_) | Fragment::Slots(_) => {}
        }
    }

    /// Whether a delta of a commit at `ts` or earlier (its stamps all at the commit's `ts`, §2.4)
    /// can no longer change this fragment: its own reset or a register write is past `ts`, which
    /// resets everything older at the position, in any encoding (§4.2, §5.1, §7 One reset per
    /// position), and a record left with no write goes (§4.2).
    pub fn settled_above(&self, ts: osis_base::Ts) -> bool {
        let reg = match self {
            Fragment::Register(r) => Some(r),
            Fragment::Slots(s) => s.reg.as_ref(),
            _ => None,
        };
        self.reset().iter().chain(reg.and_then(|r| r.write.as_ref()).map(|w| &w.stamp)).any(|x| x.ts > ts)
    }
}

fn remove_reg_writes(r: &mut Register, pred: &dyn Fn(&Dot) -> bool) {
    if r.reset.as_ref().is_some_and(|x| pred(x.dot.origin())) {
        r.reset = None;
    }
    if r.write.as_ref().is_some_and(|w| pred(w.stamp.dot.origin())) {
        r.write = None;
    }
}

fn remove_writes_elems(elems: &mut Recs<Dot, Elem>, pred: &dyn Fn(&Dot) -> bool) {
    elems.retain(|_, el| {
        remove_writes_elem(el, pred);
        el.holds()
    });
}

fn remove_writes_elem(el: &mut Elem, pred: &dyn Fn(&Dot) -> bool) {
    if el.reset.as_ref().is_some_and(|r| pred(r.dot.origin())) {
        el.reset = None;
    }
    if let Some(f) = &mut el.frag {
        f.remove_writes(pred);
        if f.is_empty() {
            el.frag = None;
        }
    }
}

/// The embedding of register `r` into slot encoding `enc`, pruned (§7); `None` for the register.
fn embedding(r: &Register, enc: crate::fragment::Encoding) -> Option<Fragment> {
    crate::state::embed(r, enc).map(|mut t| {
        t.prune(None, &mut Changes::new());
        t
    })
}

/// What `Fragment::filter_by` keeps of a fragment against another.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keep {
    /// The writes the other holds a copy of at their position and stamp.
    Held,
    /// The writes the other holds none of at their position and stamp.
    NotHeld,
}

impl Keep {
    /// Whether a write stays: `held`, the other holds a write of that stamp there.
    pub(crate) fn stays(self, held: bool) -> bool {
        match self {
            Keep::Held => held,
            Keep::NotHeld => !held,
        }
    }
}

/// A sweep under way (`Fragment::sweep_in`): its reset stamp, what the state reflects, and where
/// it reads a stored paged state, that state's view and the path of the position swept.
struct SweepCx<'c, 'v> {
    r: &'c Stamp,
    reflected: &'c dyn Fn(&Dot) -> bool,
    view: Option<&'c mut crate::page_view::View<'v>>,
    path: Vec<Step>,
}

impl SweepCx<'_, '_> {
    /// `f` one step below the position swept.
    fn below<T>(&mut self, s: Step, f: impl FnOnce(&mut Self) -> T) -> T {
        self.path.push(s);
        let r = f(self);
        self.path.pop();
        r
    }

    /// Whether a collection paged below step `s` keeps an element (the stored state's records
    /// holding only paged content: `page_view`).
    fn kept_below(&mut self, s: &Step) -> Result<bool, Error> {
        let Some(v) = self.view.as_deref_mut() else { return Ok(false) };
        let mut at = self.path.clone();
        at.push(s.clone());
        v.kept_below(&at)
    }
}

/// The sweep (`Fragment::sweep`) of a stored paged state (`Paged`; nothing gone), read a page
/// at a time: the writer holds the skeleton and a page per collection it is inside.
pub fn sweep_paged(st: crate::Paged<'_>, r: &Stamp, reflected: &dyn Fn(&Dot) -> bool) -> Result<Option<Fragment>, Error> {
    let (mut view, skeleton) = crate::page_view::View::new(st)?;
    let mut cx = SweepCx { r, reflected, view: Some(&mut view), path: Vec::new() };
    skeleton.sweep_in(&mut cx)
}
