//! Superseded parts (spec/sync-compaction.md §2): when a later part of an author makes an earlier one of its own
//! redundant, so a node drops the earlier whole. Stated over `writes::writes`, `death::winning` and read.
use crate::death::{key, winning};
use crate::state::{Content, Frag};
use crate::writes::{writes, Step};
use crate::value::Value;
use crate::stamp::Dot;
use std::collections::BTreeSet;

/// One step of a write's place.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum At {
    Field(u64),
    Case(u64),
    /// A map entry by its key (a keyless record: none).
    Key(Option<Value>),
    /// A sequence, set or bag element.
    Item(Dot),
}

/// The places `f` writes at: each write's position, taken no deeper than the first map key, element, or
/// position of several encodings it lies in.
pub fn places(f: &Frag) -> BTreeSet<Vec<At>> {
    fn go(f: &Frag, path: &mut Vec<At>, out: &mut BTreeSet<Vec<At>>) {
        if f.composite().is_some_and(|c| c.reset.is_some() || c.w.is_some()) {
            out.insert(path.clone());
        }
        match f {
            Frag::Register { .. } | Frag::Slots { .. } => {
                out.insert(path.clone());
            }
            Frag::Bag { elems, .. } | Frag::Set { elems, .. } => {
                for d in elems.keys() {
                    out.insert(with(path, At::Item(d.clone())));
                }
            }
            Frag::Seq { elems, .. } => {
                for d in elems.keys() {
                    out.insert(with(path, At::Item(d.clone())));
                }
            }
            Frag::Map { entries, .. } => {
                for (_, k) in entries.keys() {
                    out.insert(with(path, At::Key(k.clone())));
                }
            }
            Frag::Struct { fields, .. } => {
                for (k, x) in fields {
                    path.push(At::Field(*k));
                    go(x, path, out);
                    path.pop();
                }
            }
            Frag::Enum { case, payloads, .. } => {
                if case.is_some() {
                    out.insert(path.clone());
                }
                for (k, x) in payloads {
                    path.push(At::Case(*k));
                    go(x, path, out);
                    path.pop();
                }
            }
        }
    }
    fn with(path: &[At], s: At) -> Vec<At> {
        let mut p = path.to_vec();
        p.push(s);
        p
    }
    let mut out = BTreeSet::new();
    go(f, &mut vec![], &mut out);
    out
}

/// Whether `f` writes a reset anywhere: a position's, an entry's or element's (a list delete included; a text
/// delete is a flag, no reset).
pub fn has_reset(f: &Frag) -> bool {
    writes(f).iter().any(|(n, _)| n.iter().any(|s| matches!(s, Step::Reset(_))))
        || has_list_delete(f)
}

fn has_list_delete(f: &Frag) -> bool {
    match f {
        Frag::Register { .. } => false,
        Frag::Slots { reg, slots } => reg.as_deref().is_some_and(has_list_delete) || slots.values().any(has_list_delete),
        Frag::Bag { elems, .. } | Frag::Set { elems, .. } => elems.values().any(|e| e.frag.as_deref().is_some_and(has_list_delete)),
        Frag::Struct { fields, .. } | Frag::Enum { payloads: fields, .. } => fields.values().any(has_list_delete),
        Frag::Map { entries, .. } => entries.values().any(|e| e.frag.as_deref().is_some_and(has_list_delete)),
        Frag::Seq { text, elems, .. } => elems.values().any(|e| !*text && e.deleted.is_some() || matches!(&e.content, Content::Frag(x) if has_list_delete(x))),
    }
}

/// The records `f` creates: map entries, sequence elements and set or bag elements whose creation it holds.
pub fn created(f: &Frag) -> BTreeSet<Dot> {
    writes(f)
        .iter()
        .filter_map(|(n, _)| {
            let last = n.last()?;
            let rec = n.iter().rev().find_map(|s| match s {
                Step::Record(d, _) | Step::Elem(d) => Some(d.clone()),
                _ => None,
            })?;
            match last {
                Step::Created(s) | Step::Write(s) if s.dot == rec => Some(rec),
                _ => None,
            }
        })
        .collect()
}

/// Whether `f` creates a sequence element: an anchor others' elements may name, which would move to its virtual
/// anchor (§6.1) were the creation dropped.
fn creates_elements(f: &Frag) -> bool {
    writes(f).iter().any(|(n, _)| n.windows(2).any(|w| matches!(w, [Step::Elem(_), Step::Created(_)])))
}

/// Whether part `q` supersedes part `p`, a part of the same author's stamped earlier (every write of `q` later than
/// every write of `p`; the caller's): `p` creates no record (a map entry, set, bag or sequence element) and the two
/// share (`shares`). A record is addressed by its dot: dropped with its creation, it would take with it what others
/// write into it, and stay live in the full join beside a removal written where it was dropped.
pub fn supersedes(q: &Frag, p: &Frag) -> bool {
    created(p).is_empty() && shares(q, p)
}

/// The rest of `supersedes`: neither writes a reset, `p` creates no sequence element, `q` writes at every place `p`
/// does, `q ⊔ p` reads as `q`, and every write of `p` into a record it does not create is dead in `p ⊔ q` (§4.8).
pub fn shares(q: &Frag, p: &Frag) -> bool {
    if has_reset(q) || has_reset(p) || creates_elements(p) || !places(p).is_subset(&places(q)) {
        return false;
    }
    let mut j = q.clone();
    j.join(p.clone());
    if j.read() != q.read() {
        return false;
    }
    let mine = created(p);
    let into_others = |n: &Vec<Step>| n.iter().any(|s| matches!(s, Step::Record(d, _) | Step::Elem(d) if !mine.contains(d)));
    let after = winning(&j);
    winning(p).iter().filter(|n| into_others(n)).all(|n| !after.contains(&key(n)))
}

/// Whether `x` writes into one of records `dots` (any write at or below a map entry or element of those dots).
pub fn writes_into(x: &Frag, dots: &BTreeSet<Dot>) -> bool {
    writes(x).iter().any(|(n, _)| n.iter().any(|s| matches!(s, Step::Record(d, _) | Step::Elem(d) if dots.contains(d))))
}
