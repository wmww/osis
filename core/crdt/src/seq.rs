//! Sequences: list (8) and text (9) (spec/crdt.md §5.7, §6): element state, join, prune,
//! presence, read, expiry, un-merge, text embedding. Wire runs live in `seq_wire`, ops and undo
//! in `seq_ops`, diff and `edit` in `seq_diff`, linearization in `linearize`.
//!
//! Hook contract: the generic code owns `Seq::meta` (reset, `W`): it joins and prunes them and
//! passes the effective reset `e` (§4.2, already including the sequence's own reset) to the
//! element hooks. Nested list content recurses through `Fragment::join_into`, `Fragment::prune`,
//! `Fragment::read`, `Enc::fragment`, `Dec::fragment`. Deaths and changes go to `Changes`.

use crate::changes::Changes;
use crate::fragment::{Encoding, Fragment, Meta, Register};
use crate::recs::{Noting, Of, Part};
use crate::seq_lin::{Lin, Plan};
use crate::seq_span::{Elems, Recs, chain_cut, cut_chains, elems_eq, last_of, nth, piece, split_at};
use crate::stamp::{Dot, Source, SourceKind, Stamp, max_opt};
use crate::state::prune_write;
use osis_base::Value;
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

/// Sequences with fewer records build their placement per use instead of caching it (tests
/// cache every sequence, so the lockstep tests check the cache).
const LIN_MIN: usize = if cfg!(test) { 1 } else { 64 };

/// `HEAD` or an element's dot (§3.2 `Anchor`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Anchor {
    Head,
    Dot(Dot),
}

/// An element's content: text, one char; list, a fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeqContent {
    None,
    Char(char),
    Frag(Box<Fragment>),
}

/// A position write `(stamp, anchor, sibling key)`; no key: the stamp is the sibling key (§5.7).
pub(crate) type PosW = (Stamp, Anchor, Option<Stamp>);

/// The sibling key of a position write: what orders it among its anchor's children (§6.1).
pub(crate) fn sib_key(p: &PosW) -> &Stamp {
    p.2.as_ref().unwrap_or(&p.0)
}

/// Whether position write `p` is creation write `c` (a creation carries no sibling key).
pub(crate) fn is_creation(p: &PosW, c: &(Stamp, Anchor)) -> bool {
    p.2.is_none() && p.0 == c.0 && p.1 == c.1
}

/// One element record (§5.7 State), identified by its creation dot. Invariant behind convergence
/// on forged copies: every char held is the payload of a stamped write (the creation's in
/// `content`, an undelete's in `undel` with `deleted`), never re-attributed at join, and one
/// creation write exists per dot (copies under other stamps are copies of it), so the record is
/// a product of LWW registers and top-2 sets whatever the arrival order. A text flag write below
/// the creation is held, beaten (one register for the char by stamp, §5.7), as `prev` is; a range
/// record is uniform in whether its flag write wins (`flag_cut`).
#[derive(Clone, Debug)]
pub struct SeqElem {
    /// The creation write `(stamp, anchor)`; text content lives and dies with it.
    pub(crate) created: Option<(Stamp, Anchor)>,
    pub(crate) content: SeqContent,
    /// The two greatest position writes, creation included, greatest first.
    pub(crate) pos: Vec<PosW>,
    /// Text: the deleted flag (LWW bool). List: the element reset, always `true`.
    pub(crate) deleted: Option<(Stamp, bool)>,
    /// Text: the char the surviving `deleted` write carries (an undelete's own value, §5.7),
    /// read where the creation's is not held; never with a `true` flag.
    pub(crate) undel: Option<char>,
    /// Elements this record stands for (a range record above 1, `seq_span`); the fields are
    /// the first element's.
    pub(crate) span: u64,
    /// A range record's creation `ts` and anchors per element, where they are not the
    /// creation's `ts` and the element before (`None`: none differ).
    pub(crate) each: Option<Box<Each>>,
}

/// The creations of a range record's elements: element `i`'s `ts` is `ts[from + i]` (else the
/// creation's) and its anchor `at[from + i]` (`None` there or no `at`: the element before; never
/// the element before itself, so equal records hold equal entries). The pieces cut from one
/// record share the arrays.
#[derive(Clone, Debug)]
pub(crate) struct Each {
    pub(crate) ts: Option<Arc<[osis_base::Ts]>>,
    pub(crate) at: Option<Arc<[Option<Anchor>]>>,
    pub(crate) from: usize,
}

/// Per element, whatever the arrays' storage.
impl PartialEq for SeqElem {
    fn eq(&self, o: &SeqElem) -> bool {
        (&self.created, &self.content, &self.pos, &self.deleted, self.undel, self.span) == (&o.created, &o.content, &o.pos, &o.deleted, o.undel, o.span)
            && ((self.each.is_none() && o.each.is_none()) || (1..self.span).all(|i| self.ts_at(i) == o.ts_at(i) && self.own_anchor(i) == o.own_anchor(i)))
    }
}
impl Eq for SeqElem {}

/// A list or text fragment. Equality is per element, whatever the split into range records.
#[derive(Clone)]
pub struct Seq {
    pub(crate) text: bool,
    pub(crate) meta: Meta,
    elems: Noting<Dot, SeqElem>,
    /// Placement cache (`seq_lin`) of a sequence of `LIN_MIN` records or more: built on first
    /// use, kept up by joins that add elements, move them or change flags and content, dropped
    /// by any other change of `elems`. Not part of equality.
    lin: OnceLock<Arc<Lin>>,
    /// Set while the records are held in part: record lookups outside the pages loaded, and a whole pass over the
    /// records, are misses (`recs::asking`). Not part of equality.
    part: Option<Box<Part>>,
}

impl PartialEq for Seq {
    fn eq(&self, o: &Seq) -> bool {
        self.text == o.text && self.meta == o.meta && elems_eq(&self.elems, &o.elems)
    }
}
impl Eq for Seq {}

impl std::fmt::Debug for Seq {
    /// Per element, as equality is: two equal sequences print alike, whatever their split.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seq").field("text", &self.text).field("meta", &self.meta).field("elems", &crate::seq_span::expand((*self.elems).clone())).finish()
    }
}

impl Seq {
    pub fn empty(text: bool) -> Seq {
        Seq::new(text, Meta::default(), BTreeMap::new())
    }
    pub(crate) fn new(text: bool, meta: Meta, elems: Elems) -> Seq {
        Seq { text, meta, elems: elems.into(), lin: OnceLock::new(), part: None }
    }
    pub fn encoding(&self) -> Encoding {
        if self.text { Encoding::Text } else { Encoding::List }
    }
    /// Every element record, by dot: a miss unless all are loaded.
    pub(crate) fn elems(&self) -> &Elems {
        self.every();
        &self.elems
    }
    /// The records loaded: a miss unless those in `[lo, hi)` are.
    pub(crate) fn within(&self, lo: Option<&Dot>, hi: Option<&Dot>) -> &Elems {
        self.part.iter().for_each(|p| p.within(lo, hi));
        &self.elems
    }
    /// Those loaded: for who keeps the pages.
    pub(crate) fn loaded(&self) -> &Elems {
        &self.elems
    }
    /// The records for a change the placement cache does not follow (it is dropped).
    pub(crate) fn elems_mut(&mut self) -> &mut Elems {
        self.every();
        self.lin.take();
        self.elems.all_mut()
    }
    pub(crate) fn noting(&self) -> &Noting<Dot, SeqElem> {
        &self.elems
    }
    pub(crate) fn noting_mut(&mut self) -> &mut Noting<Dot, SeqElem> {
        &mut self.elems
    }
    /// `seq_span::split_at`, done.
    fn split_at(&mut self, x: &Dot) {
        split_at(&self.elems, x).for_each(|(d, e)| _ = self.elems.insert(d, e));
    }
    /// Notes every record holding a dot from `a` to `b` as changed.
    pub(crate) fn note_span(&mut self, a: &Dot, b: &Dot) {
        let held: Vec<Dot> = crate::seq_span::find(&self.elems, a).into_iter().chain(self.elems.range(a..=b)).map(|(k, _)| k.clone()).collect();
        held.iter().for_each(|k| self.elems.note(k));
    }
    pub(crate) fn into_elems(self) -> Elems {
        self.every();
        self.elems.into_held()
    }
    /// Whether a record here holds an embedded char's creation (§7; of a delta, only a snapshot
    /// carries one): a copy of a register write, whose copies span every record of its
    /// embedding, so what joining it supersedes is read in the whole sequence (`part_at`,
    /// `reach`: a write dies only once no record holds a copy).
    pub(crate) fn embeds(&self) -> bool {
        self.elems.iter().any(|(d, e)| d.src.is_derived() && e.created.is_some())
    }
    /// The records undoing `delta` reads (`seq_ops::undo` looks the pre-commit state up by the
    /// delta's dots): every record holding a dot of a delta record. O(delta), not O(sequence).
    pub(crate) fn footprint(&self, delta: &Seq) -> Seq {
        let mut keep = Elems::new();
        for (d, e) in delta.elems.iter() {
            let last = nth(d, e.span.saturating_sub(1));
            if self.part.as_ref().is_some_and(|p| !p.span(d, &last)) {
                continue;
            }
            if let Some((k, r)) = crate::seq_span::find(&self.elems, d) {
                keep.insert(k.clone(), r.clone());
            }
            for (k, r) in self.elems.range::<Dot, _>((std::ops::Bound::Excluded(d), std::ops::Bound::Included(&last))) {
                keep.insert(k.clone(), r.clone());
            }
        }
        Seq::new(self.text, self.meta.clone(), keep)
    }
    /// A record by which the sequence is present whatever a join of `x` takes (`Fragment::witness`): one `x` writes nothing of.
    pub(crate) fn witness(&self, x: Option<&Seq>) -> Option<Seq> {
        let found = self.known().find(|(k, e)| is_written(k, e, self.text) && x.is_none_or(|x| !crate::seq_span::overlaps(&x.elems, k, e.span.max(1))));
        if let (None, Some(p)) = (&found, &self.part) {
            p.of.miss(|m| m.more |= !m.any());
        }
        let (k, e) = found?;
        Some(Seq::new(self.text, Meta::default(), [(k.clone(), e.clone())].into()))
    }
    /// The placement (§6), cached from `LIN_MIN` records.
    pub(crate) fn lin(&self) -> Arc<Lin> {
        if let Some(l) = self.lin.get() {
            return l.clone();
        }
        // over records held in part a whole pass is wrong, and never kept: a miss of the placement, unless what
        // else was missed may let the next run follow instead
        if let Some(p) = &self.part {
            p.of.miss(|m| m.place |= !m.any());
        }
        let l = Arc::new(Lin::build(&self.elems, self.text));
        if self.part.is_none() && self.elems.len() >= LIN_MIN {
            let _ = self.lin.set(l.clone());
        }
        l
    }
    /// The placement cached, if any.
    pub(crate) fn lin_cached(&self) -> Option<Arc<Lin>> {
        self.lin.get().cloned()
    }
    /// Caches `l` as the placement (`None`: drops it).
    pub(crate) fn set_lin(&mut self, l: Option<Arc<Lin>>) {
        self.lin = OnceLock::new();
        if let Some(l) = l {
            let _ = self.lin.set(l);
        }
    }
    /// Held in part from now on as the state's collection `id`, none of it loaded.
    pub(crate) fn set_part(&mut self, id: u32) {
        self.hold_in(Part::new(id));
    }
    /// Held in part from now on, `part` of it loaded.
    pub(crate) fn hold_in(&mut self, part: Part) {
        self.part = Some(Box::new(part));
    }
    /// Its records that are loaded as all that write them are known: one not covered may be taken by another.
    fn known(&self) -> impl Iterator<Item = (&Dot, &SeqElem)> {
        self.elems.iter().filter(|(d, e)| self.part.as_ref().is_none_or(|p| p.reaches(Some(d), Some(&nth(d, e.span.max(1))))))
    }
    /// Held whole from now on, if every record was loaded: whether it is.
    pub(crate) fn hold_whole(&mut self) -> bool {
        crate::recs::hold_whole(&mut self.part)
    }
    /// `recs::put_page`. Its placement stays: the records are its own.
    pub(crate) fn put_page(&mut self, range: crate::recs::DotRange, page: Seq) -> bool {
        crate::recs::put_page(&mut self.elems, &mut self.part, range, page.elems.into_held())
    }
    /// Whose misses are noted of it, if it is held in part.
    pub(crate) fn held_in_part(&self) -> Option<Of> {
        self.part.as_ref().map(|p| p.of)
    }
    /// A miss unless every record is loaded.
    pub(crate) fn every(&self) {
        if let Some(p) = &self.part {
            p.of.miss(|m| m.all = true);
        }
    }
    /// The records, misses noted outside the pages loaded.
    pub(crate) fn covered(&self) -> Covered<'_> {
        Covered { elems: &self.elems, part: self.part.as_deref() }
    }
    /// Whether a record holds element `d` (a write of it), a miss noted outside the pages loaded.
    pub(crate) fn holds(&self, d: &Dot) -> bool {
        self.covered().find(d).is_some()
    }
    /// Whether the record lookup of `d` is outside the pages loaded (a miss noted).
    fn uncovered(&self, d: &Dot) -> bool {
        self.part.as_ref().is_some_and(|p| !p.span(d, d))
    }
    /// Whether a cached placement is held and equals a whole pass (tests).
    #[cfg(any(test, fuzzing))]
    pub(crate) fn lin_check(&self) -> Option<bool> {
        self.lin.get().map(|l| **l == Lin::build(&self.elems, self.text) && l.map_ok())
    }
}

// ---- state hooks (§4, §5.7)

impl SeqElem {
    /// A text element's char as it reads (§5.7 Live): one register over the creation and the
    /// flag writes, by stamp, a flag winning a tie. The creation winning: its char; an undelete:
    /// the undelete's own; a delete: none. None without a creation (content lives and dies with
    /// it). An undelete whose char is gone (expired, purged, never carried) hides the element:
    /// it has no char to read.
    pub(crate) fn char(&self) -> Option<char> {
        self.char_by().map(|x| x.0)
    }
    /// `char` with the write it is the value of (§4.7): an undelete's flag write, or `None` for
    /// the creation.
    pub(crate) fn char_by(&self) -> Option<(char, Option<&Stamp>)> {
        let (c, _) = self.created.as_ref()?;
        match &self.deleted {
            Some((f, false)) if f >= c => self.undel.map(|u| (u, Some(f))),
            Some((f, true)) if f >= c => None,
            _ => if let SeqContent::Char(c) = self.content { Some((c, None)) } else { None },
        }
    }
    /// A char the record holds for the element, shown or not (undo): the winning write's
    /// first (an undelete's under a winning flag, else the creation's), else the other; with
    /// the write it is the value of, as `char_by`.
    pub(crate) fn held_char(&self) -> Option<(char, Option<&Stamp>)> {
        self.created.as_ref()?;
        let c = if let SeqContent::Char(c) = self.content { Some((c, None)) } else { None };
        let u = self.undel.zip(self.deleted.as_ref()).map(|(u, f)| (u, Some(&f.0)));
        if self.win_flag().is_some() { u.or(c) } else { c.or(u) }
    }
    /// Text: the flag write winning the char register (§5.7): one at or above the creation, or
    /// any without a creation held. One below the creation is held, beaten.
    pub(crate) fn win_flag(&self) -> Option<&(Stamp, bool)> {
        self.deleted.as_ref().filter(|f| self.created.as_ref().is_none_or(|c| f.0 >= c.0))
    }
    /// Text: deleted, its winning flag write a delete (§5.7).
    pub(crate) fn deletes(&self) -> bool {
        self.win_flag().is_some_and(|f| f.1)
    }
    /// An empty record (a delta's element edit or flag write fills it).
    pub(crate) fn bare() -> SeqElem {
        SeqElem { created: None, content: SeqContent::None, pos: Vec::new(), deleted: None, undel: None, span: 1, each: None }
    }
    /// The creation `ts` of element `i` (a range record's, `seq_span`).
    pub(crate) fn ts_at(&self, i: u64) -> Option<osis_base::Ts> {
        let (c, _) = self.created.as_ref()?;
        let each = self.each.as_ref().and_then(|x| Some((x.ts.as_ref()?, x.from)));
        Some(each.and_then(|(ts, from)| ts.get(from + usize::try_from(i).ok()?)).copied().unwrap_or(c.ts))
    }
    /// The creation anchor of element `i` of a range record: its own where given, else the
    /// element before (`d` the record's key).
    pub(crate) fn anchor_at(&self, d: &Dot, i: u64) -> Option<Anchor> {
        let (_, a) = self.created.as_ref()?;
        if i == 0 {
            return Some(a.clone());
        }
        Some(self.own_anchor(i).unwrap_or_else(|| Anchor::Dot(nth(d, i - 1))))
    }
    /// Element `i`'s anchor where it is not the element before (`i` above 0).
    pub(crate) fn own_anchor(&self, i: u64) -> Option<Anchor> {
        self.created.as_ref()?;
        let x = self.each.as_ref()?;
        x.at.as_ref()?.get(x.from + usize::try_from(i).ok()?)?.clone()
    }
    /// The creation stamp of element `i` (record key `d`).
    pub(crate) fn creation_at(&self, d: &Dot, i: u64) -> Option<Stamp> {
        Some(Stamp { ts: self.ts_at(i)?, dot: nth(d, i) })
    }
    /// Whether the creation counts toward presence (§4.3): a list's always; a text's with its
    /// char held or under a flag write (snapshots drop a deleted char, an undelete carries its own).
    fn creation_counts(&self, text: bool) -> bool {
        !text || matches!(self.content, SeqContent::Char(_)) || self.deleted.is_some()
    }
    /// The deleted flag (text) or element reset (list) is set.
    pub(crate) fn flag(&self) -> bool {
        self.deleted.as_ref().is_some_and(|d| d.1)
    }
    /// Whether the record holds a write, and so stays (§4.2): one with none goes, and what
    /// anchors at its dot is placed at a virtual anchor (§6.1), as where it was never held.
    fn is_record(&self) -> bool {
        self.created.is_some() || !self.pos.is_empty() || self.deleted.is_some() || matches!(self.content, SeqContent::Frag(_))
    }
    /// The flag write's stamp (a list element's reset, `E_elem` input).
    pub(crate) fn reset(&self) -> Option<Stamp> {
        self.deleted.as_ref().map(|d| d.0.clone())
    }
}

/// Prunes one record's writes under `e` (§4.2, §5.7); `false` if the record goes.
fn prune_elem(el: &mut SeqElem, text: bool, e: Option<&Stamp>, ch: &mut Changes) -> bool {
    prune_fields(el, e, ch);
    let ee = if text { e.cloned() } else { max_opt(e.cloned(), el.reset()) };
    if let SeqContent::Frag(f) = &mut el.content {
        f.prune(ee.as_ref(), ch);
        if f.is_empty() {
            el.content = SeqContent::None;
        }
    }
    content_rule(el, text);
    el.is_record()
}

/// Prunes the creation, position and flag writes.
fn prune_fields(el: &mut SeqElem, e: Option<&Stamp>, ch: &mut Changes) {
    prune_write(&mut el.created, e, ch);
    if el.created.is_none() {
        el.each = None;
    }
    if let Some(e) = e {
        el.pos.retain(|(s, _, _)| {
            if *s >= *e {
                return true;
            }
            ch.touch();
            false
        });
    }
    prune_write(&mut el.deleted, e, ch);
    if el.deleted.is_none() {
        el.undel = None;
    }
}

/// Text content lives and dies with the creation write (§5.7).
fn content_rule(el: &mut SeqElem, text: bool) {
    if text && el.created.is_none() && matches!(el.content, SeqContent::Char(_)) {
        el.content = SeqContent::None;
    }
}

/// Top-2 of the union of position writes (§5.7).
fn join_pos(s: &mut Vec<PosW>, inc: Vec<PosW>, ch: &mut Changes) {
    if inc.is_empty() {
        return;
    }
    let before = s.clone();
    s.extend(inc);
    top2(s);
    // a fresh write, or a copy of one with a greater anchor (§4.1 copy order)
    if *s != before {
        ch.touch();
    }
}

/// Keeps the two greatest position writes, greatest first; of copies of one write the greatest
/// anchor, then the greatest sibling key, none below any (§4.1 copy order, §5.7).
pub(crate) fn top2(s: &mut Vec<PosW>) {
    s.sort_by(|a, b| b.cmp(a));
    s.dedup_by(|a, b| a.0 == b.0);
    s.truncate(2);
}

/// Joins record `de` into existing record `se` under `e` (§5.7 Join).
fn merge_elem(se: &mut SeqElem, de: SeqElem, text: bool, e: Option<&Stamp>, ch: &mut Changes) {
    let mut de = de;
    // a text char without a creation is no one's payload (§5.7)
    content_rule(&mut de, text);
    // one creation per dot: copies under other stamps are one write, the greater stamp wins
    // whole (anchor and char) and the lesser goes, as a position write too (§5.7 Join); of two
    // copies of one stamp the greater anchor and the greater char (§4.1 copy order)
    match (&de.created, &se.created) {
        (Some(a), Some(b)) if a.0 > b.0 => {
            let old = b.clone();
            se.pos.retain(|p| !is_creation(p, &old));
            se.created = de.created.take();
            se.each = de.each.take();
            if text {
                se.content = std::mem::replace(&mut de.content, SeqContent::None);
            }
            ch.touch();
        }
        (Some(a), Some(b)) if a.0 < b.0 => {
            let lost = a.clone();
            de.pos.retain(|p| !is_creation(p, &lost));
            de.created = None;
            if text {
                de.content = SeqContent::None;
            }
        }
        _ => {
            if de.created > se.created {
                se.created = de.created.take();
                se.each = de.each.take();
                ch.touch();
            }
        }
    }
    let raised = join_flag(se, de.deleted, de.undel, ch);
    join_pos(&mut se.pos, de.pos, ch);
    prune_fields(se, e, ch);
    let ee = max_opt(e.cloned(), se.reset());
    if raised
        && !text
        && let SeqContent::Frag(x) = &mut se.content
    {
        x.prune(ee.as_ref(), ch);
    }
    match de.content {
        SeqContent::None => {}
        SeqContent::Char(c) => {
            // the greater char of two copies (§4.1 copy order)
            if match se.content {
                SeqContent::None => true,
                SeqContent::Char(x) => c > x,
                SeqContent::Frag(_) => false,
            } {
                se.content = SeqContent::Char(c);
                ch.touch();
            }
        }
        SeqContent::Frag(mut f) => match &mut se.content {
            SeqContent::Frag(x) => x.join_into(*f, ee.as_ref(), ch),
            _ => {
                f.prune(ee.as_ref(), ch);
                ch.touch();
                se.content = SeqContent::Frag(f);
            }
        },
    }
    if matches!(&se.content, SeqContent::Frag(x) if x.is_empty()) {
        se.content = SeqContent::None;
    }
    content_rule(se, text);
}

/// Joins flag write `d` (with an undelete's char `u`) into `se`'s: later wins; of copies of one
/// write `true` over `false`, then a char over none, then the greater char (§4.1 copy order).
/// Whether `d` took the place.
fn join_flag(se: &mut SeqElem, d: Option<(Stamp, bool)>, u: Option<char>, ch: &mut Changes) -> bool {
    let Some(d) = d else { return false };
    match &se.deleted {
        Some(x) if x.0 == d.0 => {
            if (x.1, se.undel) < (d.1, u) {
                se.deleted = Some(d);
                se.undel = u;
                ch.touch();
            }
            false
        }
        Some(x) if x.0 > d.0 => false,
        _ => {
            se.deleted = Some(d);
            se.undel = u;
            ch.touch();
            true
        }
    }
}

/// The records of a sequence whose placement is held in part: a lookup outside the pages
/// loaded is a miss (`recs::asking`).
pub(crate) struct Covered<'a> {
    elems: &'a Elems,
    part: Option<&'a Part>,
}

impl Recs for Covered<'_> {
    fn find(&self, d: &Dot) -> Option<(&Dot, &SeqElem)> {
        if self.part.is_some_and(|p| !p.span(d, d)) {
            return None;
        }
        crate::seq_span::find(self.elems, d)
    }
    fn starting(&self, a: &Dot, b: &Dot) -> Option<Vec<(&Dot, &SeqElem)>> {
        if self.part.is_some_and(|p| !p.span(a, b)) {
            return None;
        }
        Some(self.elems.range(a..=b).collect())
    }
    fn get(&self, d: &Dot) -> Option<&SeqElem> {
        if self.part.is_some_and(|p| !p.span(d, d)) {
            return None;
        }
        self.elems.get(d)
    }
}

/// Joins `d`'s element records into `s` and prunes what lands against `e`. A record is cut
/// where the state's records start (ranges of the state are first split at its bounds), so each
/// piece meets one state record of its own span, or none.
pub(crate) fn join_elems(s: &mut Seq, d: Seq, e: Option<&Stamp>, ch: &mut Changes) {
    d.every();
    let held = s.part.take();
    let part = held.as_deref();
    // how the cached placement follows each record, decided before that record joins
    let mut plans = s.lin.get().map(|_| Vec::with_capacity(d.elems.len()));
    // a plan failing on a placement held in part: the rest are still planned (and the plans then
    // dropped), so one run notes every record's misses, not a run per record
    let mut failed = false;
    for (dot, de) in d.elems.into_held() {
        part.iter().for_each(|p| _ = p.span(&dot, &nth(&dot, de.span.max(1) - 1)));
        let n = plans.as_ref().map_or(0, Vec::len);
        if let (Some(ps), Some(l)) = (plans.as_mut(), s.lin.get()) {
            let ok = l.plan(&Covered { elems: &s.elems, part }, &dot, &de, ps);
            if !ok && l.partial().is_some() {
                failed = true;
            } else if !ok {
                plans = None;
            }
        }
        let was = ch.take_changed();
        join_one(s, dot, de, e, ch);
        // a record that changed nothing (a duplicate, a re-embedding) moves nothing; only the
        // records it split need their rows cut
        if !ch.is_changed()
            && let Some(ps) = plans.as_mut()
        {
            let tail = ps.split_off(n);
            ps.extend(tail.into_iter().filter(|p| matches!(p.1, Plan::Cut)));
        }
        if was {
            ch.touch();
        }
    }
    if failed {
        plans = None;
    }
    let ok = match (plans, s.lin.get_mut()) {
        (Some(ps), Some(l)) => Arc::make_mut(l).follow(&Covered { elems: &s.elems, part }, s.text, ps),
        _ => false,
    };
    if !ok {
        s.lin.take();
    }
    s.part = held;
}

/// Follows a copy of the placement of `s` through joining `d` into a copy of its records: whether it
/// followed. A placement held in part notes its misses and its work, the plan of each of `d`'s
/// records included.
pub(crate) fn dry_follow(s: &Seq, d: &Seq) -> bool {
    let lin = s.lin();
    if d.text != s.text || d.meta.reset.is_some() {
        return false;
    }
    if let Some(p) = lin.partial() {
        p.worked(d.elems.len().max(1));
    }
    let mut t = s.clone();
    join_elems(&mut t, d.clone(), s.meta.reset.as_ref(), &mut Changes::new());
    t.lin.get().is_some()
}

/// Joins one record of a delta (`join_elems`).
fn join_one(s: &mut Seq, dot: Dot, de: SeqElem, e: Option<&Stamp>, ch: &mut Changes) {
    // a record meeting none of the state's (a page of the state's own, a new element): as is
    if !crate::seq_span::overlaps(&s.elems, &dot, de.span.max(1)) {
        join_record(s, dot, de, false, e, ch);
        return;
    }
    let span = de.span.max(1);
    let last = nth(&dot, span - 1);
    s.split_at(&dot);
    s.split_at(&nth(&dot, span));
    // (offset, length, a state record starts there)
    let mut segs: Vec<(u64, u64, bool)> = Vec::new();
    let mut cur = 0u64;
    for (k, ke) in s.elems.range(&dot..=&last) {
        if k.src == dot.src {
            let off = k.ctr - dot.ctr;
            if off > cur {
                segs.push((cur, off - cur, false));
            }
            segs.push((off, ke.span, true));
            cur = off.saturating_add(ke.span);
        } else if let SourceKind::Derived(u) = k.src.kind() {
            // a `Derived(S, c)` record sits between `(S, c)` and `(S, c + 1)`
            let cut = u.ctr.saturating_sub(dot.ctr).saturating_add(1).min(span);
            if cut > cur {
                segs.push((cur, cut - cur, false));
                cur = cut;
            }
        }
    }
    if cur < span {
        segs.push((cur, span - cur, false));
    }
    if let [(0, n, existing)] = segs.as_slice()
        && *n == span
    {
        join_record(s, dot, de, *existing, e, ch);
    } else {
        for (off, n, existing) in segs {
            let (pd, pe) = piece(&dot, &de, off, n);
            join_record(s, pd, pe, existing, e, ch);
        }
    }
}

/// Joins record `de` into the state record at `dot` of the same span (`existing`) or as a new
/// record, first cutting a creation chain that straddles `e`.
fn join_record(s: &mut Seq, dot: Dot, de: SeqElem, existing: bool, e: Option<&Stamp>, ch: &mut Changes) {
    let text = s.text;
    let cut = chain_cut(&dot, &de, e).or_else(|| if existing && e.is_some() { s.elems.get(&dot).and_then(|se| chain_cut(&dot, se, e)) } else { None });
    if let Some(c) = cut {
        if existing {
            s.split_at(&nth(&dot, c));
        }
        let (a, ea) = piece(&dot, &de, 0, c);
        let (b, eb) = piece(&dot, &de, c, de.span - c);
        join_record(s, a, ea, existing, e, ch);
        join_record(s, b, eb, existing, e, ch);
        return;
    }
    // range creations of other stamps (copies of one creation dot, §4.1), or content beside
    // other writes: element by element, each keeping both creations as position writes
    if existing
        && de.span > 1
        && s.elems.get(&dot).is_some_and(|se| !whole_merge(&de, se))
    {
        for k in 1..de.span {
            s.split_at(&nth(&dot, k));
        }
        for k in 0..de.span {
            let (pd, pe) = piece(&dot, &de, k, 1);
            join_record(s, pd, pe, true, e, ch);
        }
        return;
    }
    if existing {
        if let Some(se) = s.elems.get_mut(&dot) {
            merge_elem(se, de, text, e, ch);
            if !se.is_record() {
                s.elems.remove(&dot);
            }
        }
    } else {
        let mut de = de;
        if prune_elem(&mut de, text, e, ch) {
            ch.touch();
            s.elems.insert(dot.clone(), de);
        }
    }
    if text && let Some(k) = s.elems.get(&dot).and_then(|el| flag_cut(&dot, el)) {
        s.split_at(&nth(&dot, k));
    }
}

/// Whether range records `de` and `se` of one span join whole, staying ranges: one has no
/// creation or both the same creations, and neither content.
fn whole_merge(de: &SeqElem, se: &SeqElem) -> bool {
    let chains = match (&de.created, &se.created) {
        (Some(a), Some(b)) => a == b && (1..de.span).all(|i| de.ts_at(i) == se.ts_at(i) && de.own_anchor(i) == se.own_anchor(i)),
        _ => true,
    };
    chains && matches!((&de.content, &se.content), (SeqContent::None, SeqContent::None))
}

/// For a text range record whose creations straddle its flag write: the first element created
/// above it (element i is created at its own `ts`, at `dot + i`), from which the creation beats the flag
/// (§5.7). Cut there by every join, as decoding cuts its records, a range record stays uniform in
/// whether its flag wins.
fn flag_cut(dot: &Dot, el: &SeqElem) -> Option<u64> {
    let (Some((c, _)), Some((f, _))) = (&el.created, &el.deleted) else { return None };
    let at = |i: u64| el.creation_at(dot, i).unwrap_or_else(|| c.clone());
    let (mut lo, mut hi) = (0u64, el.span);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if at(mid) > *f { hi = mid } else { lo = mid + 1 }
    }
    (lo > 0 && lo < el.span).then_some(lo)
}

/// Prunes every element record under effective reset `e`; records left with no write go (§4.2).
pub(crate) fn prune_elems(s: &mut Seq, e: Option<&Stamp>, ch: &mut Changes) {
    let text = s.text;
    let elems = s.elems_mut();
    cut_chains(elems, e);
    elems.retain(|_, el| prune_elem(el, text, e, ch));
}

/// Greatest stamp inside the elements; with `valued`, only presence-counting writes (§4.3).
/// Records held in part: a look at every record, unless nothing is placed.
pub(crate) fn inner_max(s: &Seq, valued: bool) -> Option<Stamp> {
    if let Some(p) = &s.part
        && s.lin.get().is_none_or(|l| l.p.len() > 0)
    {
        p.of.miss(|m| m.all = true);
    }
    let mut m: Option<Stamp> = None;
    for (d, e) in s.elems.iter() {
        let creation = !valued || e.creation_counts(s.text);
        // a range's greatest creation is its last element's
        if creation {
            m = max_opt(m, e.created.as_ref().map(|c| last_of(d, e, &c.0)));
        }
        // the creation write sits in `pos` too
        for p in e.pos.iter().filter(|p| creation || p.0.dot != *d) {
            m = max_opt(m, Some(last_of(d, e, &p.0)));
        }
        m = max_opt(m, e.reset());
        if let SeqContent::Frag(f) = &e.content {
            m = max_opt(m, if valued { max_opt(f.written(), f.reset()) } else { f.all_max() });
        }
    }
    m
}

/// `inner_max(s, true).is_some()`, stopping at the first presence-counting write. Records held
/// in part (a placement held in part attached) are written if a visible element is placed (it
/// has a creation or content that reads); else, if none loaded is, the lookup misses them all.
pub(crate) fn has_written(s: &Seq) -> bool {
    if s.known().any(|(d, e)| is_written(d, e, s.text)) {
        return true;
    }
    let Some(p) = &s.part else { return false };
    if s.lin.get().is_some_and(|l| l.p.shown() > 0) {
        return true;
    }
    p.of.miss(|m| m.more = true);
    false
}

/// Whether record `e` of `d` holds a presence-counting write (`has_written`).
fn is_written(d: &Dot, e: &SeqElem, text: bool) -> bool {
    let creation = e.creation_counts(text);
    (creation && e.created.is_some())
        || e.pos.iter().any(|p| creation || p.0.dot != *d)
        || e.deleted.is_some()
        || matches!(&e.content, SeqContent::Frag(f) if f.present() || f.reset().is_some())
}

/// Whether any record exists (emptiness, §4.2). Records held in part (a placement held in part
/// attached) exist if anything is placed; without a placement the lookup misses them all.
pub(crate) fn has_records(s: &Seq) -> bool {
    if !s.elems.is_empty() {
        return true;
    }
    let Some(p) = &s.part else { return false };
    if let Some(l) = s.lin.get() {
        return l.p.len() > 0;
    }
    p.of.miss(|m| m.more = true);
    false
}

/// Visible elements in order: not deleted, with content that reads (§5.7 Read). Never inside a
/// range record (ranges have no content).
pub(crate) fn visible(s: &Seq) -> Vis {
    Vis(s.lin())
}

/// What sequence ops read of the records.
impl Seq {
    /// The record starting at `d` (a visible element's is its own).
    pub(crate) fn rec(&self, d: &Dot) -> Option<&SeqElem> {
        if self.uncovered(d) {
            return None;
        }
        self.elems.get(d)
    }
    /// The record holding element `d`.
    pub(crate) fn holding(&self, d: &Dot) -> Option<&SeqElem> {
        if self.uncovered(d) {
            return None;
        }
        crate::seq_span::find(&self.elems, d).map(|x| x.1)
    }
}

/// The visible elements of a placement (`visible`).
pub(crate) struct Vis(pub Arc<Lin>);

impl Vis {
    pub(crate) fn len(&self) -> usize {
        self.0.p.shown()
    }
    /// Visible element `k`.
    pub(crate) fn get(&self, k: usize) -> Option<&Dot> {
        self.0.p.vis_nth(k).map(|r| &r.dot)
    }
    pub(crate) fn iter(&self) -> impl Iterator<Item = &Dot> + '_ {
        self.0.p.vis().map(|r| &r.dot)
    }
    /// Visible text elements of `s` (whose placement this is) with their chars: a row's own,
    /// else (a placement held in part keeps none in its stored rows) its record's, a miss noted
    /// outside the pages loaded; an element whose char is missed is left out.
    pub(crate) fn chars<'a>(&'a self, s: &'a Seq) -> impl Iterator<Item = (&'a Dot, char)> + 'a {
        let part = self.0.partial().is_some();
        self.0.p.vis().filter_map(move |r| {
            let c = r.ch.or_else(|| part.then(|| s.rec(&r.dot)).flatten().and_then(SeqElem::char));
            Some((&r.dot, c?))
        })
    }
}

pub(crate) fn is_visible(e: &SeqElem, text: bool) -> bool {
    if text {
        return e.char().is_some();
    }
    // a list element is live while its creation is held and above the element's reset, and its
    // content reads (§5.7 Live): a write newer than the reset never shows the element again
    let Some((c, _)) = &e.created else { return false };
    if e.reset().is_some_and(|r| *c <= r) {
        return false;
    }
    matches!(&e.content, SeqContent::Frag(f) if f.reads())
}

/// The read of a present sequence: string or list (§5.7 Read, §6).
pub(crate) fn read(s: &Seq) -> Option<Value> {
    Some(match s.text {
        true => Value::Str(visible(s).chars(s).map(|x| x.1).collect()),
        false => Value::List(shown(s).into_iter().filter_map(Fragment::read).collect()),
    })
}

/// The content of each element of list `s` that it reads, in order.
pub(crate) fn shown(s: &Seq) -> Vec<&Fragment> {
    let vis = visible(s);
    // visible elements mostly follow each other in dot order (a run typed or pasted): step
    // to the next record, searching only where the order jumps
    let mut it = s.elems.range::<Dot, _>(..);
    let mut out = Vec::with_capacity(vis.len());
    for d in vis.iter() {
        let mut cur = it.next();
        if cur.is_none_or(|c| c.0 != d) {
            it = s.elems.range::<Dot, _>(d..);
            cur = it.next().filter(|c| c.0 == d);
            if cur.is_none() {
                // held in part: a record outside the pages loaded is a miss
                s.uncovered(d);
            }
        }
        if let Some((_, SeqElem { content: SeqContent::Frag(f), .. })) = cur
            && f.present()
        {
            out.push(&**f);
        }
    }
    out
}

/// `Fragment::filter_by` of a sequence, element by element.
pub(crate) fn filter_by(s: &mut Seq, ts: &[&Seq], keep: crate::lifecycle::Keep) {
    let text = s.text;
    let elems = crate::seq_span::expand(std::mem::take(s.elems_mut()));
    let mut out = Elems::new();
    let covered: Vec<Covered<'_>> = ts.iter().map(|t| t.covered()).collect();
    for (d, mut el) in elems {
        let ts: Vec<std::borrow::Cow<'_, SeqElem>> = covered.iter().filter_map(|t| t.elem(&d)).collect();
        if !keep.stays(el.created.as_ref().is_some_and(|(s, _)| ts.iter().any(|t| t.created.as_ref().is_some_and(|x| x.0 == *s)))) {
            el.created = None;
        }
        el.pos.retain(|p| keep.stays(ts.iter().any(|t| t.pos.iter().any(|q| q.0 == p.0))));
        if !keep.stays(el.deleted.as_ref().is_some_and(|(s, _)| ts.iter().any(|t| t.deleted.as_ref().is_some_and(|x| x.0 == *s)))) {
            el.deleted = None;
            el.undel = None;
        }
        if let SeqContent::Frag(f) = &mut el.content {
            let theirs: Vec<&Fragment> = ts.iter().filter_map(|t| if let SeqContent::Frag(x) = &t.content { Some(&**x) } else { None }).collect();
            f.filter_by(&theirs, keep);
            if f.is_empty() {
                el.content = SeqContent::None;
            }
        }
        content_rule(&mut el, text);
        if el.is_record() {
            out.insert(d, el);
        }
    }
    *s.elems_mut() = out;
}

/// Removes every write whose origin dot matches `pred` (`Fragment::remove_writes`): an element a
/// matching dot created loses its creation (anchor and char), others' writes on and in it stay;
/// its record goes where no write is left (what anchors at it is placed at a virtual anchor, §6.1).
pub(crate) fn remove_writes(s: &mut Seq, pred: &dyn Fn(&Dot) -> bool) {
    let bad = |st: &Stamp| pred(st.dot.origin());
    remove_writes_in(s.elems_mut(), pred, &bad);
}

/// `remove_writes`, and a prune, of the records holding an element of `at`'s alone.
pub(crate) fn remove_gone_at(s: &mut Seq, at: &Seq, pred: &dyn Fn(&Dot) -> bool) {
    let text = s.text;
    let mut held = s.footprint(at).elems.into_held();
    for k in held.keys() {
        s.elems.remove(k);
    }
    remove_writes_in(&mut held, pred, &|st| pred(st.dot.origin()));
    for (k, mut e) in held {
        if prune_elem(&mut e, text, None, &mut Changes::new()) {
            s.elems.insert(k, e);
        }
    }
    s.lin.take();
}

fn remove_writes_in(elems: &mut Elems, pred: &dyn Fn(&Dot) -> bool, bad: &dyn Fn(&Stamp) -> bool) {
    // a range record may span deltas: edited per element
    let ranges: Vec<Dot> = elems.iter().filter(|(d, e)| e.span > 1 && (0..e.span).any(|k| pred(nth(d, k).origin()))).map(|(d, _)| d.clone()).collect();
    let held: Elems = ranges.into_iter().filter_map(|k| elems.remove(&k).map(|e| (k, e))).collect();
    elems.extend(crate::seq_span::expand(held));
    elems.retain(|d, el| {
        let theirs = pred(d.origin());
        let had = el.pos.len();
        el.pos.retain(|p| !bad(&p.0));
        if el.deleted.as_ref().is_some_and(|x| bad(&x.0)) {
            el.deleted = None;
            el.undel = None;
        }
        if theirs {
            el.created = None;
            if !matches!(el.content, SeqContent::Frag(_)) {
                el.content = SeqContent::None;
            }
        }
        // a creation kept is a position write of the top 2 again where a removed one beat it
        // (§5.7 `pos`)
        if el.pos.len() < had
            && let Some((st, a)) = &el.created
        {
            el.pos.push((st.clone(), a.clone(), None));
            top2(&mut el.pos);
        }
        if let SeqContent::Frag(f) = &mut el.content {
            f.remove_writes(pred);
            if f.is_empty() {
                el.content = SeqContent::None;
            }
        }
        el.is_record()
    });
}

/// Elements of the embedding of register `r` into a text slot (§7); the caller sets the reset.
/// Their stamps `(s.ts, Derived(s.dot), i)` already order right after `s` (`Dot`'s order, §2.2).
pub(crate) fn embed_text(r: &Register) -> BTreeMap<Dot, SeqElem> {
    let mut out = BTreeMap::new();
    let Some(w) = &r.write else { return out };
    let Value::Str(text) = &w.value else { return out };
    let Some(src) = Source::derived(w.stamp.dot.clone()) else { return out };
    let mut prev = Anchor::Head;
    for (i, c) in text.chars().enumerate() {
        let d = Dot::new(src.clone(), i as u64 + 1);
        let st = Stamp { ts: w.stamp.ts, dot: d.clone() };
        out.insert(d.clone(), SeqElem { created: Some((st.clone(), prev.clone())), content: SeqContent::Char(c), pos: vec![(st, prev, None)], deleted: None, undel: None, span: 1, each: None });
        prev = Anchor::Dot(d);
    }
    out
}

/// Makes the copies of register `r`'s write `s` in its `Derived` records (creations and their
/// positions at stamps `(s.ts, Derived(s.dot), i)`, their chars) equal its embedding (§7): a copy
/// of the write with another value (§4.1 copy order) embeds other chars, which go with it. Records left holding nothing go (§4.2); the embedding is joined in
/// after. The placement cache is kept when nothing differs. Whether anything differed.
pub(crate) fn fit_embedding(s: &mut Seq, r: &Register) -> bool {
    let Some(w) = &r.write else { return false };
    let Some(src) = Source::derived(w.stamp.dot.clone()) else { return false };
    let range = Dot::new(src.clone(), 0)..=Dot::new(src, u64::MAX);
    if !s.text || s.elems().range(range.clone()).next().is_none() {
        return false;
    }
    let emb = embed_text(r);
    // the embedding's stamp for record `d`: a creation under another stamp is a write of its own
    let copy = |d: &Dot, st: &Stamp| st.ts == w.stamp.ts && st.dot == *d;
    let differs = |d: &Dot, e: &SeqElem| {
        let x = emb.get(d).and_then(|x| x.created.as_ref().map(|c| (c, &x.content)));
        let own = e.created.as_ref().is_some_and(|c| !copy(d, &c.0));
        e.created.as_ref().is_some_and(|c| copy(d, &c.0) && Some(c) != x.map(|x| x.0))
            || e.pos.iter().any(|p| copy(d, &p.0) && !x.is_some_and(|x| is_creation(p, x.0)))
            || !own && matches!(e.content, SeqContent::Char(c) if x.is_none_or(|x| *x.1 != SeqContent::Char(c)))
    };
    let bad = s.elems.range(range.clone()).any(|(d, e)| if e.span == 1 { differs(d, e) } else { crate::seq_span::expand(BTreeMap::from([(d.clone(), e.clone())])).iter().any(|(d, e)| differs(d, e)) });
    if !bad {
        return false;
    }
    let elems = s.elems_mut();
    let keys: Vec<Dot> = elems.range(range).map(|(d, _)| d.clone()).collect();
    let held: Elems = keys.into_iter().filter_map(|k| elems.remove(&k).map(|e| (k, e))).collect();
    for (d, mut e) in crate::seq_span::expand(held) {
        if differs(&d, &e) {
            if e.created.as_ref().is_some_and(|c| copy(&d, &c.0)) {
                e.created = None;
            }
            if e.created.is_none() && matches!(e.content, SeqContent::Char(_)) {
                e.content = SeqContent::None;
            }
            e.pos.retain(|p| !copy(&d, &p.0));
        }
        if e.is_record() {
            elems.insert(d, e);
        }
    }
    true
}

// ---- wire hooks (§3.2 Run, §3.3)

pub(crate) use crate::seq_wire::{Runs, decode_elems, encode_elems};

// ---- op hooks (§5.7 Ops, Undo; §9): `seq_ops`, `seq_diff`

pub(crate) use crate::seq_diff::{diff, diff_values};
pub(crate) use crate::seq_ops::{create, element_at, op, overlay, undo, wrap_element};

