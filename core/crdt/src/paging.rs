//! Local paging hooks (notes/local-store.md, Units): a node keeps a large collection (map, set,
//! bag, list, text) at the root or in a field of a root struct as pages of consecutive elements
//! by dot, and rewrites only the pages a join touched. Element records are independent per dot
//! and struct fields per field (spec/crdt.md §4.1), so the join of the pages is the state.

use crate::fragment::{Bag, Eid, Entry, Fragment, Map, Meta, Set, Struct};
use crate::seq::Seq;
use crate::state::SlotRef;
use crate::stamp::{Dot, Stamp};
use osis_base::Value;
use std::collections::BTreeMap;
use std::ops::Bound;

fn range<'a, T>(m: &'a BTreeMap<Dot, T>, lo: Option<&Dot>, hi: Option<&Dot>) -> std::collections::btree_map::Range<'a, Dot, T> {
    let lo = lo.map_or(Bound::Unbounded, Bound::Included);
    let hi = hi.map_or(Bound::Unbounded, Bound::Excluded);
    m.range::<Dot, _>((lo, hi))
}

/// A map's records of the dots in `[lo, hi)`.
fn map_range<'a, T>(m: &'a BTreeMap<Eid, T>, lo: Option<&Dot>, hi: Option<&Dot>) -> std::collections::btree_map::Range<'a, Eid, T> {
    let lo = lo.map_or(Bound::Unbounded, |d| Bound::Included(Eid::erased(d.clone())));
    let hi = hi.map_or(Bound::Unbounded, |d| Bound::Excluded(Eid::erased(d.clone())));
    m.range((lo, hi))
}

/// The entries of `m` in `[lo, hi)`; none for `None`.
fn sub<T: Clone>(m: &BTreeMap<Dot, T>, r: Option<(Option<&Dot>, Option<&Dot>)>) -> BTreeMap<Dot, T> {
    let Some((lo, hi)) = r else { return BTreeMap::new() };
    range(m, lo, hi).map(|(d, x)| (d.clone(), x.clone())).collect()
}

impl Fragment {
    /// The number of root element records of a pageable collection (a sequence's range record
    /// counts once); `None` for other encodings.
    pub fn elem_count(&self) -> Option<usize> {
        Some(match self {
            Fragment::Map(m) => m.entries.len(),
            Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. }) => elems.len(),
            Fragment::Seq(s) => s.elems().len(),
            _ => return None,
        })
    }

    /// Dots of the root elements in `[lo, hi)` (unbounded where `None`), ascending.
    pub fn elem_dots(&self, lo: Option<&Dot>, hi: Option<&Dot>) -> Vec<Dot> {
        match self {
            Fragment::Map(m) => {
                let mut v: Vec<Dot> = map_range(&m.entries, lo, hi).map(|(id, _)| id.dot.clone()).collect();
                v.dedup();
                v
            }
            Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. }) => range(elems, lo, hi).map(|(d, _)| d.clone()).collect(),
            Fragment::Seq(s) => range(s.elems(), lo, hi).map(|(d, _)| d.clone()).collect(),
            _ => Vec::new(),
        }
    }

    /// What a paged map or set's index finds element `d` by (`PageWalk::dots_of`): the keys of a
    /// map's records of `d` holding content (a tombstone's key finds nothing live), the value of a
    /// set element. Empty for a key-erased element
    /// and other encodings.
    pub fn index_values(&self, d: &Dot) -> Vec<Value> {
        match self {
            Fragment::Map(_) => self.entry_keys(d).into_iter().cloned().collect(),
            Fragment::Set(s) => s.elems.get(d).and_then(|e| e.written()).map(|w| w.0.clone()).into_iter().collect(),
            _ => Vec::new(),
        }
    }

    /// The same collection holding only its root elements in `[lo, hi)`, with the own reset and
    /// `W` iff `meta`; `None` for other encodings.
    pub fn elem_range(&self, lo: Option<&Dot>, hi: Option<&Dot>, meta: bool) -> Option<Fragment> {
        self.elem_part(Some((lo, hi)), meta)
    }

    /// `elem_range`; `None` bounds: no elements.
    fn elem_part(&self, r: Option<(Option<&Dot>, Option<&Dot>)>, meta: bool) -> Option<Fragment> {
        let m = |x: &Meta| if meta { x.clone() } else { Meta::default() };
        Some(match self {
            Fragment::Map(x) => Fragment::Map(Map::new(m(&x.meta), r.map(|(lo, hi)| map_range(&x.entries, lo, hi).map(|(id, e)| (id.clone(), e.clone())).collect()).unwrap_or_default())),
            Fragment::Set(x) => Fragment::Set(Set::new(m(&x.meta), sub(&x.elems, r))),
            Fragment::Bag(x) => Fragment::Bag(Bag { kind: x.kind, meta: m(&x.meta), elems: sub(&x.elems, r) }),
            Fragment::Seq(x) => Fragment::Seq(Seq::new(x.text, m(&x.meta), sub(x.elems(), r))),
            _ => return None,
        })
    }

    /// What a read of this state needs of the paged collection at `path`, beyond the elements `d` writes there, to tell how a
    /// join of `d` moves it, or taking `d` out where `removing`. `paged`: every paged collection of the state. `over`: a reset of
    /// `d` reaches the collection.
    pub fn read_needs(&self, d: &Fragment, path: &[Step], paged: &Paths, over: bool, removing: bool) -> ReadNeeds {
        let (mut st, mut d, mut paged) = (Some(self), Some(d), Some(paged));
        let mut out = ReadNeeds::Nothing;
        for s in path {
            if let Step::Entry(at) = s {
                let (held, new) = (read_as_one(st, at), read_as_one(d, at));
                if over || !new.is_empty() {
                    let creates = |of: &[(&Eid, &Entry)]| of.iter().any(|(id, e)| *id == at && e.created.is_some());
                    let named = at.key().is_some_and(Value::holds_reference_or_link);
                    if joined_with_another(at, &held, paged) || joined_with_another(at, &new, None) || creates(&new) && (removing || !creates(&held)) || named && (removing || over) {
                        return ReadNeeds::Whole;
                    }
                    if named {
                        out = ReadNeeds::Any;
                    }
                }
            }
            (st, d, paged) = (st.and_then(|f| f.step(s)), d.and_then(|f| f.step(s)), paged.and_then(|p| p.next.get(s)));
        }
        out
    }

    /// Whether the collections at `paged` of this skeleton each read as their elements and the skeleton say: none lies in a
    /// record whose key another holds too.
    pub(crate) fn reads_apart(&self, paged: &Paths) -> bool {
        paged.next.iter().all(|(s, rest)| {
            let alone = if let Step::Entry(at) = s { !joined_with_another(at, &read_as_one(Some(self), at), Some(paged)) } else { true };
            alone && self.step(s).unwrap_or(&Fragment::default()).reads_apart(rest)
        })
    }

    /// Whether a read of this state shows what lies at `path`, were it there: each enum on the way is of its case (§5.2).
    pub fn shows(&self, path: &[Step]) -> bool {
        let Some((s, rest)) = path.split_first() else { return true };
        let shown = match (s, self) {
            (Step::Case(c), Fragment::Enum(x)) => x.case.as_ref().is_some_and(|w| w.case == *c),
            _ => true,
        };
        shown && self.step(s).is_none_or(|f| f.shows(rest))
    }

    /// Takes the elements of `dots` out of a map or set: those, without its reset and `W`; `None` for other encodings.
    pub fn take_elems(&mut self, dots: &std::collections::BTreeSet<Dot>) -> Option<Fragment> {
        Some(match self {
            Fragment::Map(x) => {
                let (out, rest) = std::mem::take(&mut x.entries).into_iter().partition(|(id, _)| dots.contains(&id.dot));
                *x = Map::new(x.meta.clone(), rest);
                Fragment::Map(Map::new(Meta::default(), out))
            }
            Fragment::Set(x) => {
                let (out, rest) = std::mem::take(&mut x.elems).into_iter().partition(|(d, _)| dots.contains(d));
                x.elems = rest;
                Fragment::Set(Set::new(Meta::default(), out))
            }
            _ => return None,
        })
    }

    /// The same collection with no element and no reset or `W`; `None` for other encodings.
    pub fn emptied(&self) -> Option<Fragment> {
        self.elem_part(None, false)
    }

    /// What a join along `path` meets of this fragment (a paged state joined a page at a time,
    /// spec/crdt.md §8): each position's own reset and `W` (an enum's case too) on the way, at
    /// an entry step every record of that dot with its reset (the creation and content only on
    /// the path's record), and the position at the end, a collection holding only its elements
    /// in `range` (`None`: all). A join's pruning of a position depends on these alone (§4.2,
    /// §5.6). Empty where the path leaves the fragment; a position the next step cannot enter
    /// (another encoding) is kept whole.
    pub fn spine(&self, path: &[Step], range: Option<(Option<&Dot>, Option<&Dot>)>) -> Fragment {
        let Some((s, rest)) = path.split_first() else {
            return match range {
                Some(r) => self.elem_part(Some(r), true).unwrap_or_else(|| self.clone()),
                None => self.clone(),
            };
        };
        match (s, self) {
            (Step::Field(id), Fragment::Struct(x)) => Fragment::Struct(Struct { meta: x.meta.clone(), fields: x.fields.get(id).map(|f| (*id, f.spine(rest, range))).filter(|(_, f)| !f.is_empty()).into_iter().collect() }),
            (Step::Case(id), Fragment::Enum(x)) => Fragment::Enum(crate::fragment::Enum {
                meta: x.meta.clone(),
                case: x.case.clone(),
                payloads: x.payloads.get(id).map(|f| (*id, f.spine(rest, range))).filter(|(_, f)| !f.is_empty()).into_iter().collect(),
            }),
            (Step::Entry(eid), Fragment::Map(m)) => {
                let entries = m
                    .of_dot(&eid.dot)
                    .filter_map(|(x, e)| {
                        let on = x == eid;
                        let frag = if on { e.frag.as_ref().map(|f| Box::new(f.spine(rest, range))).filter(|f| !f.is_empty()) } else { None };
                        let created = if on { e.created.clone() } else { None };
                        (e.reset.is_some() || frag.is_some() || created.is_some()).then(|| (x.clone(), crate::fragment::Entry { reset: e.reset.clone(), frag, created }))
                    })
                    .collect();
                Fragment::Map(Map::new(m.meta.clone(), entries))
            }
            _ => self.clone(),
        }
    }

    /// Whether a join of this fragment can change the elements of a collection at `path`: a
    /// reset on the way (a position's, or a record's of an entry step's dot) or a position at
    /// its end.
    pub fn reaches(&self, path: &[Step]) -> bool {
        if self.has_reset() {
            return true;
        }
        let Some((s, rest)) = path.split_first() else { return true };
        if let (Step::Entry(eid), Fragment::Map(m)) = (s, self)
            && m.of_dot(&eid.dot).any(|(_, e)| e.reset.is_some())
        {
            return true;
        }
        match self.step(s) {
            Some(f) => f.reaches(rest),
            // another encoding on the way: a join there may prune what is below
            None => !self.is_empty() && !self.steps(s),
        }
    }

    /// Whether every position of this fragment on `path` (before its end) has the encoding
    /// its next step enters (a struct for a field, an enum for a payload, a map for an entry)
    /// or is absent.
    pub fn steps_through(&self, path: &[Step]) -> bool {
        let Some((s, rest)) = path.split_first() else { return true };
        if self.is_empty() {
            return true;
        }
        if !self.steps(s) {
            return false;
        }
        self.step(s).is_none_or(|f| f.steps_through(rest))
    }

    /// Whether step `s` enters this fragment's encoding.
    fn steps(&self, s: &Step) -> bool {
        matches!((s, self), (Step::Field(_), Fragment::Struct(_)) | (Step::Case(_), Fragment::Enum(_)) | (Step::Entry(_), Fragment::Map(_)))
    }

    /// The greatest `ts` of any stamp inside (resets and `W` included).
    pub fn max_ts(&self) -> Option<osis_base::Ts> {
        self.all_max().map(|s| s.ts)
    }

    /// The dots of a sequence's visible elements `r` (by index, clamped to its length), in
    /// order; `None` for other encodings.
    pub fn visible_range(&self, r: std::ops::Range<usize>) -> Option<Vec<Dot>> {
        match self.chosen_slot() {
            SlotRef::Frag(Fragment::Seq(s)) => Some(s.lin().p.vis_range(r).into_iter().map(|x| x.dot.clone()).collect()),
            _ => None,
        }
    }

    /// What a sequence's elements `dots` read, in that order (§5.7 Read): a text's chars as one
    /// string, a list's element values. `None` if one is not a visible element here.
    pub fn read_elems(&self, dots: &[Dot]) -> Option<Value> {
        let SlotRef::Frag(Fragment::Seq(s)) = self.chosen_slot() else { return None };
        let text = s.encoding() == crate::fragment::Encoding::Text;
        let mut chars = String::new();
        let mut vals = Vec::new();
        for d in dots {
            let e = s.elems().get(d)?;
            if !crate::seq::is_visible(e, text) {
                return None;
            }
            match &e.content {
                crate::seq::SeqContent::Frag(f) => vals.push(f.read()?),
                _ => chars.push(e.char()?),
            }
        }
        Some(if text { Value::Str(chars) } else { Value::List(vals) })
    }

    /// What joining this delta can change in a pageable state of the same encoding: whether the
    /// own `W` (and so the meta) and which root elements by dot. `None` when it may change any
    /// element (a reset at the root, another encoding). For a sequence the dots come in pairs,
    /// the first and last element of each delta record (a range record covers the elements
    /// between); joining may split state records there and the records next to them.
    pub(crate) fn touched_elems(&self) -> Option<(bool, Vec<Dot>)> {
        let meta = self.meta()?;
        if meta.reset.is_some() {
            return None;
        }
        let w = meta.w.is_some();
        Some(match self {
            Fragment::Map(m) => {
                let mut v: Vec<Dot> = m.entries.keys().map(|id| id.dot.clone()).collect();
                v.dedup();
                (w, v)
            }
            Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. }) => (w, elems.keys().cloned().collect()),
            // the whole text where a copy of a register write's embedding is (`Seq::embeds`)
            Fragment::Seq(s) if s.embeds() => return None,
            Fragment::Seq(s) => (w, s.elems().iter().flat_map(|(d, e)| [d.clone(), crate::seq_span::nth(d, e.span - 1)]).collect()),
            _ => return None,
        })
    }
}

/// A step from a fragment to a position inside it, for the node's paged states: a struct field,
/// an enum payload, or a map entry record's content (by its dot and key).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    Field(u64),
    Case(u64),
    Entry(Eid),
}

/// A set of paths (a trie of steps): the paged collections of a state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Paths {
    /// A path ends here.
    pub here: bool,
    pub next: BTreeMap<Step, Paths>,
}

impl Paths {
    pub fn insert(&mut self, path: &[Step]) {
        match path.split_first() {
            None => self.here = true,
            Some((s, rest)) => self.next.entry(s.clone()).or_default().insert(rest),
        }
    }
    pub fn is_empty(&self) -> bool {
        !self.here && self.next.is_empty()
    }
    /// The subtrie below `path`.
    pub fn below(&self, path: &[Step]) -> Option<&Paths> {
        match path.split_first() {
            None => Some(self),
            Some((s, rest)) => self.next.get(s)?.below(rest),
        }
    }
}

/// The records of map `f` read with record `at`: those of its dot and of its key (§5.6).
fn read_as_one<'a>(f: Option<&'a Fragment>, at: &Eid) -> Vec<(&'a Eid, &'a Entry)> {
    let Some(Fragment::Map(m)) = f else { return Vec::new() };
    let of_key = at.key().and_then(|k| m.keys.get(k)).into_iter().flatten().filter(|id| id.dot != at.dot);
    m.of_dot(&at.dot).chain(of_key.filter_map(|id| m.entries.get_key_value(id))).collect()
}

/// Whether record `at` reads joined with another: of `records` (`read_as_one`), or one that only the paged collections `paged` at its
/// map tell of. What a key holds reads through all its records at once (§5.6), so their elements are not told apart.
fn joined_with_another(at: &Eid, records: &[(&Eid, &Entry)], paged: Option<&Paths>) -> bool {
    let same = |id: &Eid| id != at && (id.dot == at.dot || id.key().is_some() && id.key() == at.key());
    records.iter().any(|(id, e)| *id != at && (e.frag.is_some() || e.created.is_some())) || paged.is_some_and(|p| p.next.keys().any(|s| matches!(s, Step::Entry(id) if same(id))))
}

/// How much of a paged collection must be loaded beyond what a delta writes (`Fragment::read_needs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadNeeds {
    Nothing,
    /// An element that reads, if any does.
    Any,
    Whole,
}

/// What joining a delta can change in a paged state (`Fragment::touched_paths`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagedTouch {
    /// Anything outside the paged collections' elements (the skeleton).
    pub skeleton: bool,
    /// Per paged collection, its root elements by dot (a sequence's as (first, last) pairs per
    /// delta record).
    pub elems: BTreeMap<Vec<Step>, Vec<Dot>>,
    /// Per paged sequence, the delta's fragment there (what its placement follows).
    pub seqs: BTreeMap<Vec<Step>, Fragment>,
    /// Per paged map or set, the values whose records the join reaches wherever they are: a
    /// map's keys its records hold (a key reads as the join of its records, §5.6, so the join
    /// reaches every record of a key it reaches, `Fragment::reach`), a set's values holding
    /// references (equal values read once, §5.5).
    pub values: BTreeMap<Vec<Step>, Vec<Value>>,
}

impl Fragment {
    /// The position one step down (no `Slots` slot: a position with several encodings is a
    /// leaf here).
    pub fn step(&self, s: &Step) -> Option<&Fragment> {
        match (s, self) {
            (Step::Field(id), Fragment::Struct(x)) => x.fields.get(id),
            (Step::Case(id), Fragment::Enum(x)) => x.payloads.get(id),
            (Step::Entry(id), Fragment::Map(m)) => m.entries.get(id)?.frag.as_deref(),
            _ => None,
        }
    }

    /// `step`, mutably.
    pub fn step_mut(&mut self, s: &Step) -> Option<&mut Fragment> {
        match (s, self) {
            (Step::Field(id), Fragment::Struct(x)) => x.fields.get_mut(id),
            (Step::Case(id), Fragment::Enum(x)) => x.payloads.get_mut(id),
            (Step::Entry(id), Fragment::Map(m)) => m.entries.get_mut(id)?.frag.as_deref_mut(),
            _ => None,
        }
    }

    pub fn at_steps_mut(&mut self, path: &[Step]) -> Option<&mut Fragment> {
        match path.split_first() {
            None => Some(self),
            Some((s, rest)) => self.step_mut(s)?.at_steps_mut(rest),
        }
    }

    pub fn at_steps(&self, path: &[Step]) -> Option<&Fragment> {
        match path.split_first() {
            None => Some(self),
            Some((s, rest)) => self.step(s)?.at_steps(rest),
        }
    }

    /// The keys of a map's records of dot `d` holding content.
    pub fn entry_keys(&self, d: &Dot) -> Vec<&Value> {
        match self {
            Fragment::Map(m) => m.of_dot(d).filter(|(_, e)| e.frag.is_some()).filter_map(|(id, _)| id.key()).collect(),
            _ => Vec::new(),
        }
    }

    /// What a read of key or value `k` joins of root element `d`, alone in the collection: a
    /// map's records of `d` keyed `k` and the key-erased one (§5.6), a set's element `d` (§5.5);
    /// `None` for other encodings or where it holds none.
    pub fn key_records(&self, d: &Dot, k: &Value) -> Option<Fragment> {
        let f = match self {
            Fragment::Map(m) => Fragment::Map(Map::new(Meta::default(), m.of_dot(d).filter(|(id, _)| id.key().is_none_or(|x| x == k)).map(|(id, e)| (id.clone(), e.clone())).collect())),
            Fragment::Set(s) => Fragment::Set(Set::new(Meta::default(), s.elems.get(d).map(|e| (d.clone(), e.clone())).into_iter().collect())),
            _ => return None,
        };
        (f.elem_count() != Some(0)).then_some(f)
    }

    /// The values whose records the records of dot `d` here are read with (`PagedTouch::values`):
    /// a map's keys of the dot's records, content or not; a set's value holding a reference its
    /// element there names (a join may replace that copy, §4.1, so the records equal to it are read
    /// again).
    pub fn dot_values(&self, d: &Dot) -> Vec<&Value> {
        match self {
            Fragment::Map(m) => m.of_dot(d).filter_map(|(id, _)| id.key()).collect(),
            Fragment::Set(s) => s.elems.get(d).into_iter().filter_map(crate::fragment::Elem::reference).collect(),
            _ => Vec::new(),
        }
    }

    /// The creation stamp of map record `id` (§5.6).
    pub(crate) fn entry_created(&self, id: &Eid) -> Option<&Stamp> {
        match self {
            Fragment::Map(m) => m.entries.get(id)?.created.as_ref(),
            _ => None,
        }
    }

    /// A fragment holding `inner` at `path` and nothing else: joined into a state, whose skeleton holds the creations of the
    /// records on the path.
    pub fn wrap(path: &[Step], inner: Fragment) -> Fragment {
        Fragment::wrap_created(path.iter().map(|s| (s, None)), inner)
    }

    /// `wrap`, each entry step with its record's creation, so that it reads alone.
    pub(crate) fn wrap_created<'a>(path: impl DoubleEndedIterator<Item = (&'a Step, Option<&'a Stamp>)>, inner: Fragment) -> Fragment {
        let mut f = inner;
        for (s, created) in path.rev() {
            f = match s {
                Step::Field(id) => Fragment::Struct(Struct { meta: Meta::default(), fields: BTreeMap::from([(*id, f)]) }),
                Step::Case(id) => Fragment::Enum(crate::fragment::Enum { meta: Meta::default(), case: None, payloads: BTreeMap::from([(*id, f)]) }),
                Step::Entry(id) => Fragment::Map(Map::new(Meta::default(), BTreeMap::from([(id.clone(), crate::fragment::Entry { reset: None, frag: Some(Box::new(f)), created: created.cloned() })]))),
            };
        }
        f
    }

    /// A copy with the collections at `paths` (relative to this position) reduced to their own
    /// reset and `W`: O(what is kept), never descending into a reduced collection.
    pub fn reduced(&self, paths: &Paths) -> Fragment {
        if paths.here {
            return self.elem_part(None, true).unwrap_or_default();
        }
        if paths.next.is_empty() {
            return self.clone();
        }
        let below = |s: &Step, f: &Fragment| -> Fragment {
            match paths.next.get(s) {
                Some(p) => f.reduced(p),
                None => f.clone(),
            }
        };
        match self {
            Fragment::Struct(x) => Fragment::Struct(Struct {
                meta: x.meta.clone(),
                fields: x.fields.iter().map(|(id, f)| (*id, below(&Step::Field(*id), f))).filter(|(_, f)| !f.is_empty()).collect(),
            }),
            Fragment::Enum(x) => Fragment::Enum(crate::fragment::Enum {
                meta: x.meta.clone(),
                case: x.case.clone(),
                payloads: x.payloads.iter().map(|(id, f)| (*id, below(&Step::Case(*id), f))).filter(|(_, f)| !f.is_empty()).collect(),
            }),
            Fragment::Map(m) => {
                let entries = m
                    .entries
                    .iter()
                    .map(|(id, e)| {
                        let frag = e.frag.as_ref().map(|f| Box::new(below(&Step::Entry(id.clone()), f))).filter(|f| !f.is_empty());
                        (id.clone(), crate::fragment::Entry { reset: e.reset.clone(), frag, created: e.created.clone() })
                    })
                    .filter(|(_, e)| e.reset.is_some() || e.frag.is_some() || e.created.is_some())
                    .collect();
                Fragment::Map(Map::new(m.meta.clone(), entries))
            }
            f => f.clone(),
        }
    }

    /// Every collection (map, set, bag, list, text) reachable through `Step`s, with its path,
    /// outermost first.
    pub fn collections(&self) -> Vec<(Vec<Step>, &Fragment)> {
        let mut out = Vec::new();
        let mut stack: Vec<(Vec<Step>, &Fragment)> = vec![(Vec::new(), self)];
        while let Some((p, f)) = stack.pop() {
            if f.elem_count().is_some() {
                out.push((p.clone(), f));
            }
            let mut kids: Vec<(Step, &Fragment)> = match f {
                Fragment::Struct(x) => x.fields.iter().map(|(id, f)| (Step::Field(*id), f)).collect(),
                Fragment::Enum(x) => x.payloads.iter().map(|(id, f)| (Step::Case(*id), f)).collect(),
                Fragment::Map(m) => m.entries.iter().filter_map(|(id, e)| Some((Step::Entry(id.clone()), e.frag.as_deref()?))).collect(),
                _ => Vec::new(),
            };
            kids.reverse();
            for (s, k) in kids {
                let mut q = p.clone();
                q.push(s);
                stack.push((q, k));
            }
        }
        out
    }

    /// What joining this delta can change in a state whose collections at `paged` are kept as
    /// pages of root elements: per paged collection its elements by dot, and whether anything
    /// else (the skeleton) may change. `None` when it may change a paged collection's elements
    /// beyond those (a reset at or above it, a case change above it, another encoding there).
    pub fn touched_paths(&self, paged: &Paths) -> Option<PagedTouch> {
        let mut out = PagedTouch::default();
        let mut path = Vec::new();
        touched_walk(self, paged, &mut path, &mut out)?;
        Some(out)
    }
}

fn touched_walk(d: &Fragment, t: &Paths, path: &mut Vec<Step>, out: &mut PagedTouch) -> Option<()> {
    if t.here {
        let (w, dots) = d.touched_elems()?;
        out.skeleton |= w;
        // elements holding paged collections below
        for (s, sub) in &t.next {
            let Step::Entry(e) = s else { return None };
            // a removal names the dot alone, no key
            if matches!(d, Fragment::Map(m) if m.of_dot(&e.dot).any(|(_, x)| x.reset.is_some())) {
                return None;
            }
            if let Some(f) = d.step(s) {
                path.push(s.clone());
                touched_walk(f, sub, path, out)?;
                path.pop();
            }
        }
        if matches!(d, Fragment::Seq(_)) {
            out.seqs.insert(path.clone(), d.clone());
        }
        let values: std::collections::BTreeSet<&Value> = dots.iter().flat_map(|x| d.dot_values(x)).collect();
        if !values.is_empty() {
            out.values.entry(path.clone()).or_default().extend(values.into_iter().cloned());
        }
        out.elems.entry(path.clone()).or_default().extend(dots);
        return Some(());
    }
    if t.next.is_empty() {
        out.skeleton = true;
        return Some(());
    }
    // a position above paged collections: no reset, case change or other encoding may reach them
    if d.has_reset() || !d.is_empty() && !t.next.keys().all(|s| d.steps(s)) {
        return None;
    }
    let kids: Vec<(Step, &Fragment)> = match d {
        Fragment::Struct(x) => {
            out.skeleton |= x.meta.w.is_some();
            x.fields.iter().map(|(id, f)| (Step::Field(*id), f)).collect()
        }
        Fragment::Enum(x) => {
            if x.case.is_some() {
                return None;
            }
            out.skeleton |= x.meta.w.is_some();
            x.payloads.iter().map(|(id, f)| (Step::Case(*id), f)).collect()
        }
        Fragment::Map(m) => {
            out.skeleton |= m.meta.w.is_some();
            let mut v = Vec::new();
            for (id, e) in &m.entries {
                let s = Step::Entry(id.clone());
                // a reset of any record of the dot may prune a paged record (§5.6)
                if e.reset.is_some() && t.next.keys().any(|x| matches!(x, Step::Entry(y) if y.dot == id.dot)) {
                    return None;
                }
                out.skeleton |= e.created.is_some();
                match &e.frag {
                    Some(f) => v.push((s, &**f)),
                    None => out.skeleton = true,
                }
            }
            v
        }
        _ => return None,
    };
    for (s, f) in kids {
        match t.next.get(&s) {
            Some(sub) => {
                path.push(s);
                touched_walk(f, sub, path, out)?;
                path.pop();
            }
            None => out.skeleton = true,
        }
    }
    Some(())
}
