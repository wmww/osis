//! The evidence a unit requires (notes/evidence-derivation.md; spec/validity.md §3 Evidence
//! of a commit, Evidence of a unit). The engine keeps one over its held
//! set (`kept`), which `sync/certified.rs` reads.
//!
//! A function of the copies (commit, thing) a node holds and of each unit's things: the least set
//! the closure rules give over them. Changes come in by call (`add`, `forget`, `open_path`, `join`,
//! `leave`, `add_unit`, `remove_unit`); each extends the closure from what it adds, or closes again from the unit's seeds
//! where it can shrink it. `from_scratch` is the same closure from nothing. Generic over the thing
//! (`T`) and commit (`C`) types so it runs over held-model's worlds as over the engine's.
//!
//! The closure (E1, notes/evidence-derivation.md, The rule): a member brings every held grant write on each
//! edge of its stated paths and on each edge it writes, whatever their validity or order, and every
//! held closing part of each such edge's holder.

use osis_base::memo::Stamps;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;
use std::hash::Hash;

pub mod held;
pub(crate) mod kept;

/// An edge: (holder, target). Its holder is a thing (`H` = `T`) or, where the derivation reads key
/// grants, a key (`Holds`).
pub type Edge<T, H = T> = (H, T);

/// A grant's holder as the derivation takes it (spec/permissions.md §1.1): a thing, or a key, which
/// holds no read.
pub trait Holds<T>: Ord + Copy + Debug + Hash + From<T> {
    /// The thing it is, if a thing: only a thing closes (spec/permissions.md §1.5 Close).
    fn as_thing(&self) -> Option<T>;
}

impl<T: Ord + Copy + Debug + Hash> Holds<T> for T {
    fn as_thing(&self) -> Option<T> {
        Some(*self)
    }
}
/// A copy: a commit's parts on one thing, (commit ID, thing).
pub type CopyId<C, T> = (C, T);
/// Held copies with their parts.
pub type HeldCopies<C, T, H = T> = BTreeMap<CopyId<C, T>, Vec<Part<T, H>>>;

/// A unit's evidence: each copy with the reason it is in it.
pub type Required<C, T, H = T> = BTreeMap<CopyId<C, T>, Reason<T, H>>;

/// A grant write's facts (its edge is (holder, the copy's thing)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Write<H> {
    pub holder: H,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind<H> {
    /// A part with no grant write: content, a purge request, a compaction snapshot, a `keys.0` write.
    Content,
    Write(Write<H>),
    /// A closing part of its copy's thing (spec/permissions.md §1.5 Close): indexed on the thing's
    /// close, the edge (thing, thing), which every edge the thing holds brings.
    Close,
}

/// One part of a held copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part<T, H = T> {
    pub kind: Kind<H>,
    /// The edges of the path its commit states for the thing, its key hop first; `None` while
    /// that path is not known here (a split entry that has not opened): it brings none.
    pub hops: Option<Vec<Edge<T, H>>>,
}

impl<T, H> Part<T, H> {
    pub fn new(kind: Kind<H>, hops: Option<Vec<Edge<T, H>>>) -> Self {
        Part { kind, hops }
    }
}

/// Why a copy is in a unit's evidence (the first reason found).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reason<T, H = T> {
    /// A grant write on an edge the set uses.
    Grant(Edge<T, H>),
}

/// Work done, by kind (count tests: notes/evidence-derivation.md, Incremental).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Atom counts moved (a body's edges in a unit).
    pub atoms: usize,
    /// Edges a closure took in.
    pub edges: usize,
    /// Copies a closure looked at.
    pub visits: usize,
    /// Closures computed again from seeds.
    pub closes: usize,
    /// Bodies read (taken in or out of a unit).
    pub bodies: usize,
}

impl std::ops::Sub for Counts {
    type Output = Counts;
    fn sub(self, b: Counts) -> Counts {
        let d = |x: usize, y: usize| x.saturating_sub(y);
        Counts {
            atoms: d(self.atoms, b.atoms),
            edges: d(self.edges, b.edges),
            visits: d(self.visits, b.visits),
            closes: d(self.closes, b.closes),
            bodies: d(self.bodies, b.bodies),
        }
    }
}

/// The held copies and what the closure looks them up by.
#[derive(Clone, Debug)]
struct Ix<C, T, H, S> {
    copies: HeldCopies<C, T, H>,
    on_thing: BTreeMap<T, BTreeSet<C>>,
    /// Copies with a grant write on the edge, or (a thing's edge on itself) a closing part of
    /// the thing (`found_by`).
    on_edge: BTreeMap<Edge<T, H>, BTreeSet<CopyId<C, T>>>,
    /// The stamps of what a closure looks up (`Row`), and of each unit's closure: a derived
    /// value that read the derivation moves with the rows it read (`osis_base::memo`).
    stamps: Stamps,
    unit: std::marker::PhantomData<S>,
}

/// What a reader of the derivation depends on, as its stamps name it: one closure lookup (a
/// copy's parts, the copies on an edge) or one unit's
/// closure (`required`, `edges`).
#[derive(Hash)]
enum Row<'a, C, T, H, S> {
    Copy(&'a CopyId<C, T>),
    Edge(&'a Edge<T, H>),
    Unit(&'a S),
}

impl<C: Hash, T: Hash, H: Hash, S: Hash> Ix<C, T, H, S> {
    fn read(&self, r: Row<'_, C, T, H, S>) {
        self.stamps.read(&r);
    }
    fn wrote(&self, r: Row<'_, C, T, H, S>) {
        self.stamps.wrote(&r, true);
    }
}

/// A unit's closure over its seeds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Closure<C, T, H> {
    members: Required<C, T, H>,
    edges: BTreeSet<Edge<T, H>>,
}

impl<C, T, H> Default for Closure<C, T, H> {
    fn default() -> Self {
        Closure { members: BTreeMap::new(), edges: BTreeSet::new() }
    }
}

/// What the bodies of a unit bring, each with the number of bodies bringing it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Atoms<T, H> {
    edges: BTreeMap<Edge<T, H>, usize>,
}

impl<T, H> Default for Atoms<T, H> {
    fn default() -> Self {
        Atoms { edges: BTreeMap::new() }
    }
}

#[derive(Clone, Debug)]
struct UnitState<C, T, H> {
    things: BTreeSet<T>,
    atoms: Atoms<T, H>,
    closure: Closure<C, T, H>,
}

enum Item<C, T, H> {
    Edge(Edge<T, H>),
    Copy(CopyId<C, T>, Reason<T, H>),
}

/// What an update leaves to do: closures to extend, units to close again.
struct Todo<C, T, H, S> {
    work: BTreeMap<S, Vec<Item<C, T, H>>>,
    dirty: BTreeSet<S>,
}

impl<C, T, H, S> Default for Todo<C, T, H, S> {
    fn default() -> Self {
        Todo { work: BTreeMap::new(), dirty: BTreeSet::new() }
    }
}

impl<C, T, H, S: Ord + Clone> Todo<C, T, H, S> {
    fn push(&mut self, unit: &S, item: Item<C, T, H>) {
        self.work.entry(unit.clone()).or_default().push(item);
    }
}

/// The evidence of every unit registered (`S`: how a unit is named), over one node's held copies.
#[derive(Clone, Debug)]
pub struct Evidence<C, T, H = T, S = T> {
    ix: Ix<C, T, H, S>,
    units: BTreeMap<S, UnitState<C, T, H>>,
    edge_units: BTreeMap<Edge<T, H>, BTreeSet<S>>,
    member_units: BTreeMap<CopyId<C, T>, BTreeSet<S>>,
    thing_units: BTreeMap<T, BTreeSet<S>>,
    counts: Counts,
}

impl<C, T, H, S> Default for Evidence<C, T, H, S>
where
    C: Ord + Copy + Debug + Hash,
    T: Ord + Copy + Debug + Hash,
    H: Holds<T>,
    S: Ord + Copy + Debug + Hash,
{
    fn default() -> Self {
        Self::new()
    }
}

/// The edges a part's grant write sets (at most one).
fn own_edge<T: Copy, H: Copy>(p: &Part<T, H>, on: T) -> Option<Edge<T, H>> {
    match p.kind {
        Kind::Write(w) => Some((w.holder, on)),
        Kind::Content | Kind::Close => None,
    }
}

/// The edge a part is found by (`Ix::on_edge`): the one its grant write sets, or a closing part's
/// close (its thing's edge on itself).
fn found_by<T: Copy, H: Holds<T>>(p: &Part<T, H>, on: T) -> Option<Edge<T, H>> {
    match p.kind {
        Kind::Close => Some((H::from(on), on)),
        _ => own_edge(p, on),
    }
}

/// The close of edge `e`'s holder (`found_by`), where it is a thing.
fn close_of<T: Copy, H: Holds<T>>(e: &Edge<T, H>) -> Option<Edge<T, H>> {
    e.0.as_thing().map(|g| (e.0, g))
}

impl<C, T, H, S> Evidence<C, T, H, S>
where
    C: Ord + Copy + Debug + Hash,
    T: Ord + Copy + Debug + Hash,
    H: Holds<T>,
    S: Ord + Copy + Debug + Hash,
{
    pub fn new() -> Self {
        let ix = Ix {
            copies: BTreeMap::new(),
            on_thing: BTreeMap::new(),
            on_edge: BTreeMap::new(),
            stamps: Stamps::named("evidence"),
            unit: std::marker::PhantomData,
        };
        Evidence { ix, units: BTreeMap::new(), edge_units: BTreeMap::new(), member_units: BTreeMap::new(), thing_units: BTreeMap::new(), counts: Counts::default() }
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The whole derivation is read (a read no row names).
    fn read_all(&self) {
        self.ix.stamps.read_all();
    }

    /// The copies S's evidence holds (things outside its unit), each with a reason.
    pub fn required(&self, unit: &S) -> Option<&Required<C, T, H>> {
        self.ix.read(Row::Unit(unit));
        self.units.get(unit).map(|s| &s.closure.members)
    }

    /// The edges S's evidence uses.
    pub fn edges(&self, unit: &S) -> Option<&BTreeSet<Edge<T, H>>> {
        self.ix.read(Row::Unit(unit));
        self.units.get(unit).map(|s| &s.closure.edges)
    }

    /// The edges S's bodies bring and how many bring each.
    pub fn atoms(&self, unit: &S) -> Option<&BTreeMap<Edge<T, H>, usize>> {
        self.read_all();
        self.units.get(unit).map(|s| &s.atoms.edges)
    }

    /// S's evidence computed from nothing over the held copies (the same closure).
    pub fn from_scratch(&self, unit: &S) -> Option<Required<C, T, H>> {
        self.from_scratch_counted(unit).map(|r| r.0)
    }

    /// `from_scratch` with the work it did.
    pub fn from_scratch_counted(&self, unit: &S) -> Option<(Required<C, T, H>, Counts)> {
        let mut counts = Counts::default();
        let cl = self.closed_counted(unit, &mut counts)?;
        Some((cl.members, counts))
    }

    /// S's closure from nothing.
    fn closed_from_scratch(&self, unit: &S) -> Option<Closure<C, T, H>> {
        self.closed_counted(unit, &mut Counts::default())
    }

    fn closed_counted(&self, unit: &S, counts: &mut Counts) -> Option<Closure<C, T, H>> {
        self.read_all();
        let s = self.units.get(unit)?;
        let atoms = self.atoms_of(&s.things, counts);
        let work: Vec<Item<C, T, H>> = atoms.edges.keys().map(|e| Item::Edge(*e)).collect();
        let mut cl = Closure::default();
        close(&self.ix, &s.things, &mut cl, work, counts);
        Some(cl)
    }

    /// The evidence of copies `seeds` alone (spec/validity.md §3 Evidence of a commit): the
    /// closure from what each brings (its parts' known path edges, the edges its grant writes set,
    /// the seeds left out. What a Prove's copies or a stranded report carry beside their copies.
    pub fn closure_of(&self, seeds: &BTreeSet<CopyId<C, T>>) -> Required<C, T, H> {
        let mut work = Vec::new();
        for c in seeds {
            self.ix.read(Row::Copy(c));
            for p in self.ix.copies.get(c).into_iter().flatten() {
                work.extend(p.hops.iter().flatten().chain(&own_edge(p, c.1)).map(|e| Item::Edge(*e)));
            }
        }
        let mut cl = Closure::default();
        close(&self.ix, &BTreeSet::new(), &mut cl, work, &mut Counts::default());
        cl.members.retain(|c, _| !seeds.contains(c));
        cl.members
    }

    /// What the bodies on `unit`'s things bring, from nothing.
    fn atoms_of(&self, unit: &BTreeSet<T>, counts: &mut Counts) -> Atoms<T, H> {
        let mut atoms = Atoms::default();
        for t in unit {
            for c in self.ix.on_thing.get(t).into_iter().flatten() {
                counts.bodies += 1;
                for e in self.body_atoms(&(*c, *t)) {
                    *atoms.edges.entry(e).or_insert(0) += 1;
                }
            }
        }
        atoms
    }

    /// Checks the incremental state against itself built from nothing (tests, at teardown or every
    /// step): per unit its evidence and atoms equal from scratch, and the reverse indexes
    /// (edge, member, thing → units) hold exactly what the units do.
    pub fn check(&self) -> Result<(), String> {
        self.read_all();
        let mut edge_units: BTreeMap<Edge<T, H>, BTreeSet<S>> = BTreeMap::new();
        let mut member_units: BTreeMap<CopyId<C, T>, BTreeSet<S>> = BTreeMap::new();
        let mut thing_units: BTreeMap<T, BTreeSet<S>> = BTreeMap::new();
        for (unit, s) in &self.units {
            // the same copies (each with the first reason found, which may differ)
            let scratch = self.closed_from_scratch(unit).map(|c| c.members).unwrap_or_default();
            if scratch.keys().ne(s.closure.members.keys()) {
                return Err(format!("unit {unit:?}: incremental {:?} from scratch {scratch:?}", s.closure.members));
            }
            let atoms = self.atoms_of(&s.things, &mut Counts::default());
            if atoms != s.atoms {
                return Err(format!("unit {unit:?}: atoms {:?}, counted {atoms:?}", s.atoms));
            }
            for e in &s.closure.edges {
                edge_units.entry(*e).or_default().insert(*unit);
            }
            for m in s.closure.members.keys() {
                member_units.entry(*m).or_default().insert(*unit);
            }
            for t in &s.things {
                thing_units.entry(*t).or_default().insert(*unit);
            }
        }
        // `leave` may leave a thing's set empty
        let things: BTreeMap<T, BTreeSet<S>> = self.thing_units.iter().filter(|(_, s)| !s.is_empty()).map(|(k, v)| (*k, v.clone())).collect();
        if edge_units != self.edge_units || member_units != self.member_units || thing_units != things {
            return Err("a reverse index (edge, member, thing → units) is stale".into());
        }
        Ok(())
    }

    /// Registers `unit` with no things.
    pub fn add_unit(&mut self, unit: S) {
        if self.units.contains_key(&unit) {
            return;
        }
        self.ix.stamps.moved();
        self.ix.wrote(Row::Unit(&unit));
        self.units.insert(unit, UnitState { things: BTreeSet::new(), atoms: Atoms::default(), closure: Closure::default() });
    }

    /// `unit` registered no more: its things and closure go, in proportion to them.
    pub fn remove_unit(&mut self, unit: &S) {
        let Some(s) = self.units.remove(unit) else { return };
        self.ix.stamps.moved();
        self.ix.wrote(Row::Unit(unit));
        for e in &s.closure.edges {
            remove_from(&mut self.edge_units, e, unit);
        }
        for m in s.closure.members.keys() {
            remove_from(&mut self.member_units, m, unit);
        }
        for t in &s.things {
            remove_from(&mut self.thing_units, t, unit);
        }
    }

    /// The units registered.
    pub fn units(&self) -> impl Iterator<Item = S> + '_ {
        self.read_all();
        self.units.keys().copied()
    }

    /// `unit`'s things as registered (`join`).
    pub fn unit_of(&self, unit: &S) -> Option<&BTreeSet<T>> {
        self.ix.read(Row::Unit(unit));
        self.units.get(unit).map(|s| &s.things)
    }

    /// The held copies with their parts.
    pub fn copies(&self) -> &HeldCopies<C, T, H> {
        self.read_all();
        &self.ix.copies
    }

    /// `t` joins S's unit.
    pub fn join(&mut self, unit: &S, t: T) {
        self.retag(unit, t, true);
    }

    /// `t` leaves S's unit.
    pub fn leave(&mut self, unit: &S, t: T) {
        self.retag(unit, t, false);
    }

    /// `t` joins S's unit (`joins`) or leaves it: copies on t become bodies, or what the bodies on
    /// t still need becomes copies.
    fn retag(&mut self, unit: &S, t: T, joins: bool) {
        let Some(s) = self.units.get_mut(unit) else { return };
        let moved = if joins { s.things.insert(t) } else { s.things.remove(&t) };
        if !moved {
            return;
        }
        self.ix.stamps.moved();
        self.ix.wrote(Row::Unit(unit));
        let had = s.closure.members.keys().any(|c| c.1 == t);
        if joins {
            self.thing_units.entry(t).or_default().insert(*unit);
        } else if let Some(x) = self.thing_units.get_mut(&t) {
            x.remove(unit);
        }
        let mut todo = Todo::default();
        for c in self.ix.on_thing.get(&t).cloned().unwrap_or_default() {
            self.body_move(unit, &(c, t), joins, &mut todo);
        }
        if had || !joins {
            todo.dirty.insert(*unit);
        }
        self.settle(todo);
    }

    /// A copy held from now on (a copy already held is taken again with these facts).
    pub fn add(&mut self, c: CopyId<C, T>, parts: Vec<Part<T, H>>) {
        if self.ix.copies.contains_key(&c) {
            self.forget(&c);
        }
        let mut todo = Todo::default();
        self.ix.stamps.moved();
        self.ix.wrote(Row::Copy(&c));
        self.ix.on_thing.entry(c.1).or_default().insert(c.0);
        for p in &parts {
            let Some(e) = found_by(p, c.1) else { continue };
            self.ix.wrote(Row::Edge(&e));
            self.ix.on_edge.entry(e).or_default().insert(c);
            for unit in self.edge_units.get(&e).cloned().unwrap_or_default() {
                todo.push(&unit, Item::Copy(c, Reason::Grant(e)));
            }
        }
        self.ix.copies.insert(c, parts);
        for unit in self.thing_units.get(&c.1).cloned().unwrap_or_default() {
            self.body_move(&unit, &c, true, &mut todo);
        }
        self.settle(todo);
    }

    /// A copy no longer held.
    pub fn forget(&mut self, c: &CopyId<C, T>) {
        self.forget_all([*c]);
    }

    /// Copies no longer held, settled once (a compaction dropping many bodies closes each unit
    /// it shrinks once, not once per body). A forget only shrinks: it queues closes again, never
    /// closure work, so the copies' order is free.
    pub fn forget_all(&mut self, cs: impl IntoIterator<Item = CopyId<C, T>>) {
        let mut todo = Todo::default();
        for c in cs {
            self.forget_one(&c, &mut todo);
        }
        self.settle(todo);
    }

    fn forget_one(&mut self, c: &CopyId<C, T>, todo: &mut Todo<C, T, H, S>) {
        if !self.ix.copies.contains_key(c) {
            return;
        }
        for unit in self.thing_units.get(&c.1).cloned().unwrap_or_default() {
            self.body_move(&unit, c, false, todo);
        }
        for unit in self.member_units.get(c).cloned().unwrap_or_default() {
            todo.dirty.insert(unit);
        }
        let parts = self.ix.copies.remove(c).unwrap_or_default();
        self.ix.stamps.moved();
        self.ix.wrote(Row::Copy(c));
        remove_from(&mut self.ix.on_thing, &c.1, &c.0);
        for p in &parts {
            let Some(e) = found_by(p, c.1) else { continue };
            self.ix.wrote(Row::Edge(&e));
            remove_from(&mut self.ix.on_edge, &e, c);
        }
    }

    /// Part `i` of copy `c` now knows its path (its split entry opened here).
    pub fn open_path(&mut self, c: &CopyId<C, T>, i: usize, hops: Vec<Edge<T, H>>) {
        let Some(p) = self.ix.copies.get_mut(c).and_then(|ps| ps.get_mut(i)) else { return };
        if p.hops.is_some() {
            return;
        }
        p.hops = Some(hops.clone());
        self.ix.stamps.moved();
        self.ix.wrote(Row::Copy(c));
        let mut todo = Todo::default();
        for unit in self.thing_units.get(&c.1).cloned().unwrap_or_default() {
            self.counts.bodies += 1;
            self.atoms_move(&unit, hops.iter().copied(), true, &mut todo);
        }
        for unit in self.member_units.get(c).cloned().unwrap_or_default() {
            for e in &hops {
                todo.push(&unit, Item::Edge(*e));
            }
        }
        self.settle(todo);
    }

    // ---- bodies ----

    /// What body `c` brings: each part's path edges where known.
    fn body_atoms(&self, c: &CopyId<C, T>) -> Vec<Edge<T, H>> {
        let parts = self.ix.copies.get(c).map(Vec::as_slice).unwrap_or_default();
        parts.iter().flat_map(|p| p.hops.iter().flatten().copied()).collect()
    }

    /// Body `c` enters S (`add`) or leaves it.
    fn body_move(&mut self, unit: &S, c: &CopyId<C, T>, add: bool, todo: &mut Todo<C, T, H, S>) {
        self.counts.bodies += 1;
        let edges = self.body_atoms(c);
        self.atoms_move(unit, edges.into_iter(), add, todo);
    }

    fn atoms_move(&mut self, unit: &S, edges: impl Iterator<Item = Edge<T, H>>, add: bool, todo: &mut Todo<C, T, H, S>) {
        let Some(s) = self.units.get_mut(unit) else { return };
        for e in edges {
            self.counts.atoms += 1;
            if count(&mut s.atoms.edges, e, add) {
                if add {
                    todo.push(unit, Item::Edge(e));
                } else {
                    todo.dirty.insert(*unit);
                }
            }
        }
    }

    // ---- settling ----

    fn settle(&mut self, mut todo: Todo<C, T, H, S>) {
        for unit in std::mem::take(&mut todo.dirty) {
            todo.work.remove(&unit);
            self.reclose(&unit);
        }
        for (unit, work) in std::mem::take(&mut todo.work) {
            self.extend(&unit, work);
        }
    }

    /// Extends S's closure by `work` and indexes what it added.
    fn extend(&mut self, unit: &S, work: Vec<Item<C, T, H>>) {
        let Some(s) = self.units.get_mut(unit) else { return };
        let added = close(&self.ix, &s.things, &mut s.closure, work, &mut self.counts);
        if !added.edges.is_empty() || !added.members.is_empty() {
            self.ix.wrote(Row::Unit(unit));
        }
        for e in added.edges {
            self.edge_units.entry(e).or_default().insert(*unit);
        }
        for m in added.members {
            self.member_units.entry(m).or_default().insert(*unit);
        }
    }

    /// Closes S again from its atoms.
    fn reclose(&mut self, unit: &S) {
        let Some(s) = self.units.get_mut(unit) else { return };
        self.counts.closes += 1;
        let old = std::mem::take(&mut s.closure);
        for e in &old.edges {
            remove_from(&mut self.edge_units, e, unit);
        }
        for m in old.members.keys() {
            remove_from(&mut self.member_units, m, unit);
        }
        let Some(s) = self.units.get(unit) else { return };
        let work: Vec<Item<C, T, H>> = s.atoms.edges.keys().map(|e| Item::Edge(*e)).collect();
        self.extend(unit, work);
        // `extend` stamped what it added: a closure that only shrank is stamped here
        if self.units.get(unit).is_some_and(|s| s.closure != old) {
            self.ix.wrote(Row::Unit(unit));
        }
    }
}

/// Moves the count of `k` by one (`add`); true where it passed between 0 and 1.
fn count<K: Ord>(m: &mut BTreeMap<K, usize>, k: K, add: bool) -> bool {
    if add {
        let n = m.entry(k).or_insert(0);
        *n += 1;
        return *n == 1;
    }
    let Some(n) = m.get_mut(&k) else { return false };
    *n -= 1;
    if *n > 0 {
        return false;
    }
    m.remove(&k);
    true
}

/// Removes `v` from the set at `k`, dropping an emptied set.
fn remove_from<A: Ord, B: Ord>(m: &mut BTreeMap<A, BTreeSet<B>>, k: &A, v: &B) {
    if let Some(s) = m.get_mut(k) {
        s.remove(v);
        if s.is_empty() {
            m.remove(k);
        }
    }
}

/// What a closure step added: edges and members.
struct Added<C, T, H> {
    edges: Vec<Edge<T, H>>,
    members: Vec<CopyId<C, T>>,
}

/// The closure step (spec/validity.md §3 Evidence of a commit), from `work` over the held
/// copies: an edge brings every held copy with a grant write on it and its holder's close (the
/// copies with a closing part of it); a copy (outside the unit) brings its parts' known path edges
/// and the edges its grant writes set.
fn close<C, T, H, S>(ix: &Ix<C, T, H, S>, unit: &BTreeSet<T>, cl: &mut Closure<C, T, H>, mut work: Vec<Item<C, T, H>>, counts: &mut Counts) -> Added<C, T, H>
where
    C: Ord + Copy + Hash,
    T: Ord + Copy + Hash,
    H: Holds<T>,
    S: Hash,
{
    let mut added = Added { edges: vec![], members: vec![] };
    while let Some(item) = work.pop() {
        match item {
            Item::Edge(e) => {
                if !cl.edges.insert(e) {
                    continue;
                }
                counts.edges += 1;
                added.edges.push(e);
                ix.read(Row::Edge(&e));
                work.extend(ix.on_edge.get(&e).into_iter().flatten().map(|c| Item::Copy(*c, Reason::Grant(e))));
                work.extend(close_of(&e).filter(|x| *x != e).map(Item::Edge));
            }
            Item::Copy(c, why) => {
                counts.visits += 1;
                if unit.contains(&c.1) {
                    continue;
                }
                if cl.members.contains_key(&c) {
                    continue;
                }
                ix.read(Row::Copy(&c));
                let Some(parts) = ix.copies.get(&c) else { continue };
                cl.members.insert(c, why);
                added.members.push(c);
                for p in parts {
                    work.extend(p.hops.iter().flatten().chain(&own_edge(p, c.1)).map(|e| Item::Edge(*e)));
                }
            }
        }
    }
    added
}
