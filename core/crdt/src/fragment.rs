//! The fragment model (spec/crdt.md §1, §3.1, §5): one state shape per merge encoding. States and
//! deltas share it; a state holds every stamp in full. Sequences live in `seq`.

use crate::recs::Recs;
use crate::seq::Seq;
use crate::stamp::{Dot, Stamp};
use osis_base::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Merge encoding IDs (§3.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Encoding {
    Register = 0,
    Counter = 1,
    Max = 2,
    Min = 3,
    Struct = 4,
    Enum = 5,
    Set = 6,
    Map = 7,
    List = 8,
    Text = 9,
    /// Several encodings at one position (§7); never a schema encoding.
    Slots = 10,
}

impl Encoding {
    pub fn id(self) -> u8 {
        self as u8
    }
    /// `None` for an ID this build does not know (parks the delta, §3.1).
    pub fn from_id(id: u64) -> Option<Encoding> {
        Some(match id {
            0 => Encoding::Register,
            1 => Encoding::Counter,
            2 => Encoding::Max,
            3 => Encoding::Min,
            4 => Encoding::Struct,
            5 => Encoding::Enum,
            6 => Encoding::Set,
            7 => Encoding::Map,
            8 => Encoding::List,
            9 => Encoding::Text,
            10 => Encoding::Slots,
            _ => return None,
        })
    }
    /// The encoding an `any` position writes `v` with: the value's kind (§3.1).
    pub fn of_value(v: &Value) -> Encoding {
        match v {
            Value::Map(_) => Encoding::Map,
            Value::List(_) => Encoding::List,
            Value::Set(_) => Encoding::Set,
            Value::Enum(..) => Encoding::Enum,
            _ => Encoding::Register,
        }
    }
    pub fn bag_kind(self) -> Option<BagKind> {
        match self {
            Encoding::Counter => Some(BagKind::Counter),
            Encoding::Max => Some(BagKind::Max),
            Encoding::Min => Some(BagKind::Min),
            _ => None,
        }
    }
}

/// The three bag encodings (§5.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BagKind {
    Counter,
    Max,
    Min,
}

impl BagKind {
    pub fn encoding(self) -> Encoding {
        match self {
            BagKind::Counter => Encoding::Counter,
            BagKind::Max => Encoding::Max,
            BagKind::Min => Encoding::Min,
        }
    }
}

/// Reset and explicit presence write of a composite (§4.2, §4.3). The presence stamp `written`
/// is computed from the surviving writes; only `W` is stored.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub(crate) reset: Option<Stamp>,
    pub(crate) w: Option<Stamp>,
}

/// A register write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegWrite {
    pub(crate) stamp: Stamp,
    pub(crate) value: Value,
}

/// §5.1. Only an aspect root or a `Slots` slot carries a reset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Register {
    pub(crate) reset: Option<Stamp>,
    pub(crate) write: Option<RegWrite>,
}

/// A set or bag element: its reset and its value register (§5.2, §5.5). A record with a reset and
/// no content is a tombstone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Elem {
    pub(crate) reset: Option<Stamp>,
    pub(crate) frag: Option<Box<Fragment>>,
}

impl Elem {
    /// A tombstone: reset `r`, no content.
    pub(crate) fn tomb(r: &Stamp) -> Elem {
        Elem { reset: Some(r.clone()), frag: None }
    }
    /// Whether the record holds a write (§4.2).
    pub(crate) fn holds(&self) -> bool {
        self.reset.is_some() || self.frag.is_some()
    }
    /// An element holding fragment `f`.
    pub(crate) fn of_frag(f: Fragment) -> Elem {
        Elem { reset: None, frag: Some(Box::new(f)) }
    }
    /// The value and stamp of the element's register write; `None` for a tombstone.
    pub(crate) fn written(&self) -> Option<(&Value, &Stamp)> {
        match self.frag.as_deref() {
            Some(Fragment::Register(Register { write: Some(w), .. })) => Some((&w.value, &w.stamp)),
            _ => None,
        }
    }
    /// Its value where that may hold a reference: one at any depth, or a link, whose content may
    /// (spec/data-model.md §6, §8).
    pub(crate) fn reference(&self) -> Option<&Value> {
        self.written().map(|w| w.0).filter(|v| v.holds_reference_or_link())
    }
}

/// A map key as an entry's identity: compared by canonical encoding, bytewise (§3.3;
/// `Value` compares links by content hash alone). Shared: a key is held by its record, the key
/// index and every copy of either.
#[derive(Clone, Debug)]
pub struct Key(pub Arc<Value>);

impl Ord for Key {
    fn cmp(&self, o: &Key) -> std::cmp::Ordering {
        crate::state::opt_value_cmp(Some(&self.0), Some(&o.0))
    }
}
impl PartialOrd for Key {
    fn partial_cmp(&self, o: &Key) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl PartialEq for Key {
    fn eq(&self, o: &Key) -> bool {
        self.cmp(o) == std::cmp::Ordering::Equal
    }
}
impl Eq for Key {}
impl std::hash::Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        self.0.hash(h);
    }
}

/// A map entry record's identity (§5.6): the entry's dot and key; `None` for the dot's
/// key-erased record, holding its removals alone. Ordered by dot, the key-erased record first, then by key.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Eid {
    pub dot: Dot,
    pub key: Option<Key>,
}

impl Eid {
    pub fn new(dot: Dot, key: Option<Value>) -> Eid {
        Eid { dot, key: key.map(|k| Key(Arc::new(k))) }
    }
    /// The key-erased record of `dot`, the lowest of its records.
    pub fn erased(dot: Dot) -> Eid {
        Eid { dot, key: None }
    }
    pub fn key(&self) -> Option<&Value> {
        self.key.as_ref().map(|k| &*k.0)
    }
}

/// A map entry record (§5.6): its reset, its content, and its creation write's stamp (the
/// creation's dot is the entry's), kept while it survives pruning; the record reads only with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub(crate) reset: Option<Stamp>,
    pub(crate) frag: Option<Box<Fragment>>,
    pub(crate) created: Option<Stamp>,
}

impl Entry {
    /// A tombstone: reset `r`, no content.
    pub(crate) fn tomb(r: &Stamp) -> Entry {
        Entry { reset: Some(r.clone()), ..Entry::default() }
    }
    /// Whether the record holds a write (§4.2).
    pub(crate) fn holds(&self) -> bool {
        self.reset.is_some() || self.frag.is_some() || self.created.is_some()
    }
    /// Removes record `dot`'s writes whose origin dot `pred` accepts (`Fragment::remove_writes`):
    /// its reset, its creation (the dot's) and those in its content.
    pub(crate) fn remove_writes(&mut self, dot: &Dot, pred: &dyn Fn(&Dot) -> bool) {
        if self.reset.as_ref().is_some_and(|r| pred(r.dot.origin())) {
            self.reset = None;
        }
        if pred(dot.origin()) {
            self.created = None;
        }
        if let Some(f) = &mut self.frag {
            f.remove_writes(pred);
            if f.is_empty() {
                self.frag = None;
            }
        }
    }
}

/// Counter, max, min (§5.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bag {
    pub(crate) kind: BagKind,
    pub(crate) meta: Meta,
    pub(crate) elems: Recs<Dot, Elem>,
}

/// §5.3. Field IDs are the schema's wire IDs; unknown ones are kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Struct {
    pub(crate) meta: Meta,
    pub(crate) fields: BTreeMap<u64, Fragment>,
}

/// The case register of an enum.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseWrite {
    pub(crate) stamp: Stamp,
    pub(crate) case: u64,
}

/// §5.4. Payload writes are filed under the case they were made for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Enum {
    pub(crate) meta: Meta,
    pub(crate) case: Option<CaseWrite>,
    pub(crate) payloads: BTreeMap<u64, Fragment>,
}

/// §5.5.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Set {
    pub(crate) meta: Meta,
    pub(crate) elems: Recs<Dot, Elem>,
}

impl Set {
    /// The records at `d`'s dots, and with `refs` the records of the values holding references
    /// named there by `d`'s records and this set's (a copy's value is payload, decided
    /// by copy order, §4.1): equal values read once (§5.5), so these are what a join of `d` moves the
    /// references read of.
    fn at(&self, d: &Set, refs: bool) -> Set {
        let mut keep: BTreeMap<Dot, Elem> = d.elems.keys().filter_map(|k| Some((k.clone(), self.elems.get(k)?.clone()))).collect();
        if refs {
            let named: BTreeSet<Value> = d.elems.iter().flat_map(|(k, e)| [Some(e), keep.get(k)].into_iter().flatten().filter_map(Elem::reference)).cloned().collect();
            if !named.is_empty() {
                named.iter().for_each(|v| self.elems.of_key(v));
                for (k, e) in self.elems.loaded() {
                    if e.written().is_some_and(|(v, _)| named.contains(v)) {
                        keep.entry(k.clone()).or_insert_with(|| e.clone());
                    }
                }
            }
        }
        Set::new(self.meta.clone(), keep.into())
    }

    /// The live elements of value `v`.
    pub(crate) fn of_value(&self, v: &Value) -> impl Iterator<Item = &Dot> + '_ {
        self.elems.of_key(v);
        let v = v.clone();
        self.elems.loaded().iter().filter(move |(_, e)| e.written().is_some_and(|x| *x.0 == v)).map(|(d, _)| d)
    }

    pub(crate) fn new(meta: Meta, elems: Recs<Dot, Elem>) -> Set {
        Set { meta, elems }
    }
}

/// The live elements of a set or bag's `elems` with their reads (§5.5).
pub(crate) fn live_elems(elems: &Recs<Dot, Elem>) -> impl Iterator<Item = (&Dot, &Elem, Value)> {
    elems.iter().filter_map(|(d, e)| Some((d, e, e.frag.as_deref()?.read()?)))
}

/// §5.6.
#[derive(Clone, Default)]
pub struct Map {
    pub(crate) meta: Meta,
    pub(crate) entries: Recs<Eid, Entry>,
    /// Local index, not part of the lattice: key -> the keyed records carrying it (by `Value`
    /// equality, so links by content hash). A superset (a record gone may linger), so lookups
    /// check the record.
    pub(crate) keys: BTreeMap<Arc<Value>, BTreeSet<Eid>>,
}

impl PartialEq for Map {
    fn eq(&self, o: &Map) -> bool {
        self.meta == o.meta && self.entries == o.entries
    }
}
impl Eq for Map {}

impl std::fmt::Debug for Map {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Map").field("meta", &self.meta).field("entries", &self.entries).finish()
    }
}

impl Map {
    pub(crate) fn new(meta: Meta, entries: Recs<Eid, Entry>) -> Map {
        let mut m = Map { meta, entries, keys: BTreeMap::new() };
        m.reindex();
        m
    }
    /// Rebuilds the key index exactly.
    pub(crate) fn reindex(&mut self) {
        self.keys.clear();
        for id in self.entries.loaded().keys() {
            if let Some(k) = &id.key {
                self.keys.entry(k.0.clone()).or_default().insert(id.clone());
            }
        }
    }
    /// Lists keyed record `id` in the index.
    pub(crate) fn index_id(&mut self, id: &Eid) {
        if let Some(k) = &id.key
            && !self.keys.get(&*k.0).is_some_and(|s| s.contains(id))
        {
            self.keys.entry(k.0.clone()).or_default().insert(id.clone());
        }
    }
    /// Every key with a record, held or gone.
    pub(crate) fn every_key(&self) -> impl Iterator<Item = &Value> + '_ {
        self.entries.every();
        self.keys.keys().map(|k| &**k)
    }
    /// The keyed records of key `k`, held or gone.
    pub(crate) fn of_key(&self, k: &Value) -> impl Iterator<Item = &Eid> + '_ {
        self.entries.of_key(k);
        self.keys.get(k).into_iter().flatten()
    }
    /// The records of `dot`, the key-erased one first.
    pub(crate) fn of_dot(&self, dot: &Dot) -> impl Iterator<Item = (&Eid, &Entry)> + '_ {
        self.entries.of_dot(dot)
    }
    /// Whether keyed record `id` is live (§5.6 Live): it holds its dot's creation and a
    /// fragment that is present.
    pub(crate) fn is_live(&self, id: &Eid) -> bool {
        let Some(e) = self.entries.get(id).filter(|_| id.key.is_some()) else { return false };
        e.created.is_some() && e.frag.as_deref().is_some_and(Fragment::present)
    }
    /// What record `id` reads as: its fragment (a keyless record has none, §5.6).
    pub(crate) fn record_frag(&self, id: &Eid) -> Option<&Fragment> {
        self.entries.get(id)?.frag.as_deref()
    }
    /// What each key reads as: the join of its live records (§5.6, same-key entries read as
    /// their join).
    pub(crate) fn read_records(&self) -> BTreeMap<&Value, Fragment> {
        let mut by_key: BTreeMap<&Value, Fragment> = BTreeMap::new();
        for id in self.entries.keys() {
            let Some(k) = id.key() else { continue };
            if !self.is_live(id) {
                continue;
            }
            let Some(f) = self.record_frag(id) else { continue };
            match by_key.get_mut(k) {
                None => {
                    by_key.insert(k, f.clone());
                }
                Some(g) => {
                    g.join_into(f.clone(), None, &mut crate::changes::Changes::new());
                }
            }
        }
        by_key
    }
    /// Live records of `k`, ascending (§5.6): O(log n + records of k).
    pub(crate) fn live_ids(&self, k: &Value) -> Vec<&Eid> {
        self.of_key(k).filter(|id| self.is_live(id)).collect()
    }
}

/// A position that has seen several encodings (§7): the register slot and one slot per other
/// encoding, every slot holding the register's embedding. At least two slots; never in a
/// writer's delta.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Slots {
    pub(crate) reg: Option<Register>,
    pub(crate) slots: BTreeMap<Encoding, Fragment>,
}

/// A fragment of an aspect state or delta (§3.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fragment {
    Register(Register),
    Bag(Bag),
    Struct(Struct),
    Enum(Enum),
    Set(Set),
    Map(Map),
    /// List or text (§5.7).
    Seq(Seq),
    Slots(Slots),
}

impl Fragment {
    pub fn encoding(&self) -> Encoding {
        match self {
            Fragment::Register(_) => Encoding::Register,
            Fragment::Bag(b) => b.kind.encoding(),
            Fragment::Struct(_) => Encoding::Struct,
            Fragment::Enum(_) => Encoding::Enum,
            Fragment::Set(_) => Encoding::Set,
            Fragment::Map(_) => Encoding::Map,
            Fragment::Seq(s) => s.encoding(),
            Fragment::Slots(_) => Encoding::Slots,
        }
    }

    /// The piece of this fragment at `x`'s positions: of a struct the fields `x` holds (each
    /// narrowed the same way), of a map every record of the dots `x` holds records of (one alone narrowed too), of a set
    /// or bag the elements `x` holds, of a sequence the records holding a dot of `x`'s, each with
    /// this fragment's meta; anything else whole. A narrowed field left empty is left out (a join
    /// drops empty children). Of a set also the records of the values holding references `x`
    /// names or this fragment's records at `x`'s dots name (equal values read once, §5.5; a copy's
    /// value is payload, §4.1): what a join of `x` supersedes, or moves the references read of.
    pub fn part_at(&self, x: &Fragment) -> Fragment {
        self.piece_at(x, true)
    }

    /// `part_at` without a set's records of the references `x` names: `x`'s positions alone,
    /// what a join of `x` changes the encoding of (elements join per dot). O(x), however large
    /// the set.
    pub fn positions_at(&self, x: &Fragment) -> Fragment {
        self.piece_at(x, false)
    }

    fn piece_at(&self, x: &Fragment, refs: bool) -> Fragment {
        match (self, x) {
            (Fragment::Struct(s), Fragment::Struct(d)) => Fragment::Struct(Struct { meta: s.meta.clone(), fields: d.fields.iter().filter_map(|(id, df)| Some((*id, s.fields.get(id)?.piece_at(df, refs)))).filter(|(_, f)| !f.is_empty()).collect() }),
            (Fragment::Map(s), Fragment::Map(d)) => {
                let mut keep: BTreeMap<Eid, Entry> = BTreeMap::new();
                for id in d.entries.keys() {
                    for (e, r) in s.of_dot(&id.dot) {
                        keep.entry(e.clone()).or_insert_with(|| match (d.entries.get(e).and_then(|x| x.frag.as_deref()), &r.frag) {
                            (Some(x), Some(f)) if s.of_dot(&id.dot).count() == 1 && d.of_dot(&id.dot).count() == 1 => {
                                Entry { reset: r.reset.clone(), created: r.created.clone(), frag: Some(Box::new(f.piece_at(x, refs))).filter(|f| !f.is_empty()) }
                            }
                            _ => r.clone(),
                        });
                    }
                }
                Fragment::Map(Map::new(s.meta.clone(), keep.into()))
            }
            (Fragment::Set(s), Fragment::Set(d)) => Fragment::Set(s.at(d, refs)),
            (Fragment::Bag(s), Fragment::Bag(d)) if s.kind == d.kind => Fragment::Bag(Bag { kind: s.kind, meta: s.meta.clone(), elems: d.elems.keys().filter_map(|k| Some((k.clone(), s.elems.get(k)?.clone()))).collect() }),
            (Fragment::Seq(s), Fragment::Seq(d)) if s.encoding() == d.encoding() && !d.embeds() => Fragment::Seq(s.footprint(d)),
            _ => self.clone(),
        }
    }

    /// What of this fragment a join of `x` can change or supersede, and all that reads with it: whole wherever `x` resets the
    /// position (its own reset, or a register write, which implies one, §5.1, §7) or writes its `W` (a `Slots` position has one,
    /// §7: the join may drop a slot whole), or an enum's case; in a map every record of the keys and dots it writes (§5.6), and
    /// theirs, but inside a record read with no other only what `x` reaches there, and a `witness`; of a set also the elements
    /// equal to what it names (`Set::at`).
    ///
    /// The invariant (`tests_model::reach_holds_the_change`): with `at = st.reach(x)`, `at` and `at ⊔ x` change and supersede
    /// exactly what `st` and `st ⊔ x` do: the read values differ as the whole states' (each set element apart, and the
    /// references as `each_read_value` names them, a set's equal values once), and every winner of `at` or `x` the join kills
    /// is superseded by a write held in `at` or `x`, winning or not (the engine dates deaths by those; none is `Corrupt`).
    pub fn reach(&self, x: &Fragment) -> Fragment {
        self.reach_by(x, false)
    }

    /// `reach` of taking the writes of `x` out, where none of them superseded a write held.
    pub fn reach_out(&self, x: &Fragment) -> Fragment {
        self.reach_by(x, true)
    }

    fn reach_by(&self, x: &Fragment, out: bool) -> Fragment {
        if x.reset().is_some() || x.encoding() != self.encoding() || matches!(x, Fragment::Register(_) | Fragment::Slots(_)) {
            return self.clone();
        }
        let children = |s: &BTreeMap<u64, Fragment>, d: &BTreeMap<u64, Fragment>| d.iter().filter_map(|(id, df)| Some((*id, s.get(id)?.reach_by(df, out)))).filter(|(_, f)| !f.is_empty()).collect();
        match (self, x) {
            (Fragment::Struct(s), Fragment::Struct(d)) => Fragment::Struct(Struct { meta: s.meta.clone(), fields: children(&s.fields, &d.fields) }),
            (Fragment::Enum(s), Fragment::Enum(d)) if d.case.as_ref().is_none_or(|c| !out && s.case.as_ref().is_some_and(|x| x.case == c.case)) => {
                Fragment::Enum(Enum { meta: s.meta.clone(), case: s.case.clone(), payloads: children(&s.payloads, &d.payloads) })
            }
            (Fragment::Map(s), Fragment::Map(d)) => {
                // to a fixpoint: a record taken brings its dot's records, which bring their keys'
                let mut keep: BTreeSet<&Eid> = BTreeSet::new();
                let mut dots: Vec<&Dot> = d.entries.keys().map(|id| &id.dot).collect();
                let mut keys: BTreeSet<&Value> = d.entries.keys().filter_map(Eid::key).collect();
                dots.extend(keys.iter().flat_map(|k| s.of_key(k)).map(|id| &id.dot));
                while let Some(dot) = dots.pop() {
                    for (id, _) in s.of_dot(dot) {
                        if keep.insert(id)
                            && let Some(k) = id.key()
                            && keys.insert(k)
                        {
                            dots.extend(s.of_key(k).map(|id| &id.dot));
                        }
                    }
                }
                let alone = |id: &Eid| {
                    let key = |m: &Map| id.key().map_or(0, |k| m.of_key(k).filter(|x| m.entries.contains_key(x)).count());
                    s.of_dot(&id.dot).count() == 1 && d.of_dot(&id.dot).count() == 1 && key(s) == 1 && key(d) == 1
                };
                let of = |id: &Eid| {
                    let r = s.entries.get(id)?;
                    Some(match (d.entries.get(id), &r.frag) {
                        (Some(Entry { reset: None, created, frag: Some(y) }), Some(f)) if (created.is_none() || !out && r.created.is_some()) && alone(id) => {
                            let mut g = f.reach_by(y, out);
                            f.witness(y).into_iter().for_each(|w| _ = g.join(w));
                            Entry { reset: r.reset.clone(), frag: Some(Box::new(g)), created: r.created.clone() }
                        }
                        _ => r.clone(),
                    })
                };
                Fragment::Map(Map::new(s.meta.clone(), keep.into_iter().filter_map(|id| Some((id.clone(), of(id)?))).collect()))
            }
            _ => self.part_at(x),
        }
    }

    /// Some write of this fragment by which it is present (§4.3) whatever a join of `x` takes, alone at its place.
    pub(crate) fn witness(&self, x: &Fragment) -> Option<Fragment> {
        let none = Fragment::default();
        let child = |s: &BTreeMap<u64, Fragment>, d: Option<&BTreeMap<u64, Fragment>>| s.iter().find_map(|(k, f)| Some((*k, f.witness(d.and_then(|d| d.get(k)).unwrap_or(&none))?))).into_iter().collect();
        let of_elems = |s: &Recs<Dot, Elem>, d: Option<&Recs<Dot, Elem>>| {
            let (k, e) = s.find(|k, e| d.is_none_or(|d| !d.contains_key(k)) && (e.reset.is_some() || e.frag.as_deref().is_some_and(Fragment::present)))?;
            Some(Recs::from([(k.clone(), if e.reset.is_some() { Elem { reset: e.reset.clone(), frag: None } } else { e.clone() })]))
        };
        let f = match (self, x) {
            (Fragment::Struct(s), _) => Fragment::Struct(Struct { meta: Meta::default(), fields: child(&s.fields, if let Fragment::Struct(d) = x { Some(&d.fields) } else { None }) }),
            (Fragment::Enum(s), _) => Fragment::Enum(Enum { meta: Meta::default(), case: s.case.clone(), payloads: child(&s.payloads, if let Fragment::Enum(d) = x { Some(&d.payloads) } else { None }) }),
            (Fragment::Map(s), _) => {
                let d = if let Fragment::Map(d) = x { Some(d) } else { None };
                let (id, e) = s.entries.find(|id, e| d.is_none_or(|d| d.of_dot(&id.dot).next().is_none()) && (e.reset.is_some() || e.created.is_some() || e.frag.as_deref().is_some_and(Fragment::present)))?;
                let frag = if e.reset.is_some() || e.created.is_some() { None } else { e.frag.clone() };
                Fragment::Map(Map::new(Meta::default(), [(id.clone(), Entry { reset: e.reset.clone(), created: e.created.clone(), frag })].into()))
            }
            (Fragment::Set(s), _) => Fragment::Set(Set::new(Meta::default(), of_elems(&s.elems, if let Fragment::Set(d) = x { Some(&d.elems) } else { None })?)),
            (Fragment::Bag(s), _) => Fragment::Bag(Bag { kind: s.kind, meta: Meta::default(), elems: of_elems(&s.elems, if let Fragment::Bag(d) = x { Some(&d.elems) } else { None })? }),
            (Fragment::Seq(s), _) => Fragment::Seq(s.witness(if let Fragment::Seq(d) = x { Some(d) } else { None })?),
            (Fragment::Register(_) | Fragment::Slots(_), _) => self.clone(),
        };
        f.present().then_some(f)
    }

    /// Whether some reset is written anywhere in this fragment (a fragment's, a register's, an
    /// element's or entry's, a list delete and tombstones included; a text delete is a flag, no
    /// reset; `has_reset` judges the top alone).
    pub fn has_any_reset(&self) -> bool {
        self.resets_in(true)
    }

    /// Whether a position reset is written anywhere in this fragment (a composite's or a
    /// register's; not an element's or entry's tombstone, nor below a sequence's elements).
    pub fn has_position_reset(&self) -> bool {
        self.resets_in(false)
    }

    /// `has_any_reset` (`records`) or `has_position_reset`.
    fn resets_in(&self, records: bool) -> bool {
        let inner = |f: Option<&Fragment>| f.is_some_and(|x| x.resets_in(records));
        self.reset().is_some()
            || match self {
                Fragment::Register(_) => false,
                Fragment::Bag(Bag { elems, .. }) | Fragment::Set(Set { elems, .. }) => elems.values().any(|x| records && x.reset.is_some() || inner(x.frag.as_deref())),
                Fragment::Struct(Struct { fields: m, .. }) | Fragment::Enum(Enum { payloads: m, .. }) => m.values().any(|x| inner(Some(x))),
                Fragment::Map(m) => m.entries.values().any(|e| records && e.reset.is_some() || inner(e.frag.as_deref())),
                Fragment::Seq(s) => records && s.elems().iter().any(|(_, e)| !s.text && e.deleted.is_some() || matches!(&e.content, crate::seq::SeqContent::Frag(x) if x.resets_in(true))),
                Fragment::Slots(s) => s.slots.values().any(|x| inner(Some(x))),
            }
    }

    /// The empty fragment of `enc`; `Slots` has none (it is formed by join).
    pub fn empty(enc: Encoding) -> Option<Fragment> {
        Some(match enc {
            Encoding::Register => Fragment::Register(Register::default()),
            Encoding::Counter | Encoding::Max | Encoding::Min => {
                let kind = enc.bag_kind()?;
                Fragment::Bag(Bag { kind, meta: Meta::default(), elems: Recs::default() })
            }
            Encoding::Struct => Fragment::Struct(Struct::default()),
            Encoding::Enum => Fragment::Enum(Enum::default()),
            Encoding::Set => Fragment::Set(Set::default()),
            Encoding::Map => Fragment::Map(Map::default()),
            Encoding::List => Fragment::Seq(Seq::empty(false)),
            Encoding::Text => Fragment::Seq(Seq::empty(true)),
            Encoding::Slots => return None,
        })
    }
}
