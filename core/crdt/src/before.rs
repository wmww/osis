//! What an undo knows of the state before a commit (spec/history.md §14): the writes at some positions, joined from every body
//! that writes there, and that it knows no more.
//!
//! Invariant: each collection in it is held in part (`recs::Part`), by the records that every body was read for. Bodies joined know
//! together what each was read for, never what one was. So an undo that looks elsewhere misses it (`asking_of`), and whoever
//! joined the bodies reads more of them (osis-engine, `undo::before`).

use crate::fragment::{Bag, Elem, Entry, Enum, Fragment, Map, Set, Struct};
use crate::paging::Step;
use crate::recs::{Missed, Part};
use crate::seq::SeqElem;
use crate::seq_span::{nth, overlaps};
use crate::stamp::Dot;
use crate::winners::Place;
use std::collections::{BTreeMap, BTreeSet};

/// The IDs of its collections, apart from those of a stored state.
pub const BEFORE: std::ops::RangeFrom<u32> = 1 << 31..;

/// A field or case no write has, as no integer above `i64::MAX` is read or written (spec/data-model.md §5): what lies at those nobody
/// was asked for, as a collection held in part that holds nothing. So who goes over all the children misses it, as any collection.
const OTHERS: u64 = u64::MAX;

/// The child `id` of a struct's fields or an enum's payloads, missed where nobody was asked for it.
pub(crate) fn child(of: &BTreeMap<u64, Fragment>, id: u64) -> Option<&Fragment> {
    let f = of.get(&id);
    if f.is_none() {
        every(of);
    }
    f
}

/// The children of a struct's fields by ID, missed where nobody was asked for some.
pub(crate) fn children(of: &BTreeMap<u64, Fragment>) -> impl Iterator<Item = (u64, &Fragment)> {
    every(of);
    of.iter().filter(|(id, _)| **id != OTHERS).map(|(id, f)| (*id, f))
}

fn every(of: &BTreeMap<u64, Fragment>) {
    if let Some(Fragment::Map(others)) = of.get(&OTHERS) {
        others.entries.every();
    }
}

/// The positions it is known at, as a fragment that writes nothing there.
#[derive(Debug)]
pub struct Before {
    at: Fragment,
    places: BTreeSet<Vec<Place>>,
}

impl Before {
    /// At the positions of `delta`.
    pub fn of(delta: &Fragment) -> Before {
        let mut at = Fragment::default();
        add(&mut at, delta);
        Before { at, places: crate::touches(delta).into_iter().collect() }
    }

    /// The positions, to read a body at.
    pub fn at(&self) -> &Fragment {
        &self.at
    }

    /// The positions as `touches` names them.
    pub fn places(&self) -> Vec<Vec<Place>> {
        self.places.iter().cloned().chain(crate::touches(&self.at)).collect::<BTreeSet<_>>().into_iter().collect()
    }

    /// Holds `f`, the join of what every body writes at the positions and above them, in part: known there alone, and by their keys
    /// where `keys` says that every record of those was read. Gives where its collections lie, by ID from `BEFORE` on. `None`: it
    /// reads in another encoding somewhere there, which is told by all that is written below.
    pub fn hold(&self, f: &mut Fragment, keys: bool) -> Option<Vec<Vec<Step>>> {
        let mut paths = Vec::new();
        hold(f, &self.at, keys, &mut Vec::new(), &mut paths).then_some(paths)
    }

    /// The records `missed` by dot of the collection at `path` are to be known too; `false`: none is new. (An undo looks at stretches of
    /// a sequence where the undone delta writes alone, or at all of it.)
    pub fn ask(&mut self, path: &[Step], missed: &Missed) -> bool {
        let Some(f) = self.at.at_steps_mut(path) else { return false };
        missed.dots.iter().fold(false, |new, d| add_record(f, d.clone(), 1) | new)
    }

    /// A write by which `newest`, the join of some bodies whole, is present at `path`, and no position known is, is to be known too:
    /// whether there is one.
    pub fn ask_presence(&mut self, path: &[Step], newest: &Fragment) -> bool {
        let (Some(f), Some(x)) = (self.at.at_steps_mut(path), newest.at_steps(path)) else { return false };
        x.witness(f).is_some_and(|w| add(f, &w))
    }
}

/// Adds the record of `d`, in a sequence of the `span` elements from it, to `f`'s: whether it is new.
fn add_record(f: &mut Fragment, d: Dot, span: u64) -> bool {
    match f {
        Fragment::Map(m) if m.of_dot(&d).next().is_none() => m.entries.insert(crate::Eid::erased(d), Entry::default()).is_none(),
        Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. }) if !elems.contains_key(&d) => elems.insert(d, Elem::default()).is_none(),
        Fragment::Seq(s) if !overlaps(s.elems(), &d, span.max(1)) => s.elems_mut().insert(d, SeqElem { span: span.max(1), ..SeqElem::bare() }).is_none(),
        _ => false,
    }
}

/// Adds the positions of `x` to those of `at`: whether any is new. One in another encoding than there is not: what is read there is
/// found to be (`hold`).
fn add(at: &mut Fragment, x: &Fragment) -> bool {
    if let (Fragment::Register(r), Fragment::Register(w)) = (&mut *at, x) {
        let new = r.write.is_none() && w.write.is_some();
        *r = w.clone();
        return new;
    }
    if at.is_empty() && at.encoding() != x.encoding() {
        *at = Fragment::empty(x.encoding()).unwrap_or_default();
    }
    let children = |at: &mut BTreeMap<u64, Fragment>, x: &BTreeMap<u64, Fragment>| x.iter().fold(false, |new, (id, f)| add(at.entry(*id).or_default(), f) | new);
    match (at, x) {
        (Fragment::Struct(a), Fragment::Struct(x)) => children(&mut a.fields, &x.fields),
        (Fragment::Enum(a), Fragment::Enum(x)) => children(&mut a.payloads, &x.payloads),
        (Fragment::Map(a), Fragment::Map(x)) => x.entries.keys().fold(false, |new, id| {
            a.index_id(id);
            a.entries.insert(id.clone(), Entry::default()).is_none() | new
        }),
        (at @ (Fragment::Set(_) | Fragment::Bag(_)), Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. })) => elems.keys().fold(false, |new, d| add_record(at, d.clone(), 1) | new),
        (at @ Fragment::Seq(_), Fragment::Seq(x)) => x.elems().iter().fold(false, |new, (d, e)| add_record(at, d.clone(), e.span) | new),
        _ => false,
    }
}

/// `Before::hold` of `f` at `at`, a position reached by `path`.
fn hold(f: &mut Fragment, at: &Fragment, keys: bool, path: &mut Vec<Step>, out: &mut Vec<Vec<Step>>) -> bool {
    if f.is_empty() && f.encoding() != at.encoding() {
        *f = Fragment::empty(at.encoding()).unwrap_or_default();
    }
    if f.encoding() != at.encoding() {
        return false;
    }
    let one = |p: &mut Part, d: &Dot, span: u64| p.cover(Some((Some(d.clone()), Some(nth(d, span.max(1))))), BTreeSet::new());
    match (f, at) {
        (Fragment::Struct(Struct { fields: f, .. }), Fragment::Struct(Struct { fields: at, .. })) => return hold_children(f, at, Step::Field, keys, path, out),
        (Fragment::Enum(Enum { payloads: f, .. }), Fragment::Enum(Enum { payloads: at, .. })) => return hold_children(f, at, Step::Case, keys, path, out),
        (Fragment::Map(m), Fragment::Map(at)) => {
            let mut p = part(path, out);
            at.entries.keys().for_each(|id| one(&mut p, &id.dot, 1));
            if keys {
                p.cover(None, at.entries.keys().filter_map(|id| id.key().cloned()).collect());
            }
            m.entries.hold_in(p);
        }
        (Fragment::Set(Set { elems, .. }) | Fragment::Bag(Bag { elems, .. }), Fragment::Set(Set { elems: at, .. }) | Fragment::Bag(Bag { elems: at, .. })) => {
            let mut p = part(path, out);
            at.keys().for_each(|d| one(&mut p, d, 1));
            elems.hold_in(p);
        }
        (Fragment::Seq(s), Fragment::Seq(at)) => {
            let mut p = part(path, out);
            at.elems().iter().for_each(|(d, e)| one(&mut p, d, e.span));
            s.hold_in(p);
        }
        _ => {}
    }
    true
}

fn hold_children(f: &mut BTreeMap<u64, Fragment>, at: &BTreeMap<u64, Fragment>, step: fn(u64) -> Step, keys: bool, path: &mut Vec<Step>, out: &mut Vec<Vec<Step>>) -> bool {
    f.retain(|id, _| at.contains_key(id));
    let mut others = Map::default();
    others.entries.hold_in(part(path, out));
    for (id, x) in at {
        let c = f.entry(*id).or_default();
        path.push(step(*id));
        let ok = hold(c, x, keys, path, out);
        path.pop();
        if !ok {
            return false;
        }
    }
    f.insert(OTHERS, Fragment::Map(others));
    true
}

/// The next collection held in part, at `path`, none of it known.
fn part(path: &[Step], out: &mut Vec<Vec<Step>>) -> Part {
    out.push(path.to_vec());
    Part::new(BEFORE.start + out.len() as u32 - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recs::asking_of;
    use crate::{AnyView, Source, Writer, create};
    use osis_base::{CommitId, Value};

    // spec/history.md §14: of the state before a commit an undo is told what it was not read for, whatever holds it: another record,
    // field or case, and whether anything is there.
    #[test]
    fn what_nobody_was_asked_for_is_missed() {
        let w = |n: u8| Writer::new(crate::testutil::ts(u64::from(n) << 16), Source::commit(CommitId([n; 32])), 1);
        let make = |n: u8, v: Value| create(&mut w(n), &AnyView, &v).unwrap();
        let (one, two) = (|| Value::Int(1), || Value::Int(2));
        let set = |v: Value| Value::Set([v].into());
        let map = |k: Value| Value::Map([(k, Value::Int(0))].into());
        let field = |id: u64, n: u8| Fragment::Struct(Struct { fields: [(id, make(n, map(one())))].into(), ..Default::default() });
        let case = |id: u64, n: u8| Fragment::Enum(Enum { payloads: [(id, make(n, map(one())))].into(), ..Default::default() });
        let list = |n: u8| make(n, Value::List(vec![one()]));
        let plain = |id: u64, n: u8| Fragment::Struct(Struct { fields: [(id, make(n, one()))].into(), ..Default::default() });
        let pairs = [(plain(1, 1), plain(2, 2)), (make(1, set(one())), make(2, set(two()))), (make(1, map(one())), make(2, map(two()))), (list(1), list(2)), (field(1, 1), field(2, 2)), (case(1, 1), case(2, 2))];
        for (asked, other) in pairs {
            let known = Before::of(&asked);
            let misses = |f: &Fragment, look: &dyn Fn(&Fragment)| {
                let mut f = f.clone();
                known.hold(&mut f, true).unwrap();
                asking_of(BEFORE, || look(&f)).1.values().any(Missed::any)
            };
            let all = crate::testutil::joined(&asked, &other);
            // what was asked for is there to read, and so something is
            assert!(!misses(&all, &|f| assert!(f.present())), "{asked:?}");
            let at = |f: &Fragment, x: &Fragment| match x {
                Fragment::Struct(s) => s.fields.keys().for_each(|id| _ = f.step(&Step::Field(*id))),
                Fragment::Enum(s) => s.payloads.keys().for_each(|id| _ = f.step(&Step::Case(*id))),
                x => drop(f.positions_at(x)),
            };
            assert!(!misses(&all, &|f| at(f, &asked)), "{asked:?}");
            assert!(misses(&all, &|f| at(f, &other)), "{asked:?}");
            // (an enum without its case reads as nothing, whatever is below)
            assert!(misses(&all, &|f| _ = f.read()) || matches!(asked, Fragment::Enum(_)), "{asked:?}");
            // another's alone: it is not for this to say that nothing is there
            assert!(misses(&other, &|f| _ = f.present()), "{asked:?}");
            assert!(misses(&Fragment::default(), &|f| _ = f.present()), "{asked:?}");
        }
    }
}
