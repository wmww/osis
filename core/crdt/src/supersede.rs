//! Superseded parts (spec/sync-compaction.md §2): when a later part of an author makes an earlier
//! one of its own redundant, judged by the two fragments alone. Its reference: crdt-model's
//! `supersede` (`superseded_parts_change_no_read`).

use crate::fragment::{Fragment, Key};
use crate::seq::SeqContent;
use crate::stamp::Dot;
use crate::winners::{Kind, Place};
use std::collections::BTreeSet;

/// One step of a write's place (`Fragment::places`).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum At {
    Field(u64),
    Case(u64),
    /// A map entry by its key; a keyless record (a removal) by none.
    Key(Option<Key>),
    /// A sequence, set or bag element.
    Item(Dot),
}

impl Fragment {
    /// The places this fragment writes at: each write's position, taken no deeper than the first
    /// map key, element, or position of several encodings it lies in. A range record counts per
    /// element.
    pub fn places(&self) -> BTreeSet<Vec<At>> {
        let mut out = BTreeSet::new();
        places(self, &mut Vec::new(), &mut out);
        out
    }

    /// Whether this part supersedes part `p` of the same author stamped before it (spec/sync-compaction.md §2
    /// Superseded parts, the fragments' share): neither writes a reset (`has_any_reset`), `p`
    /// creates no sequence element (an anchor: dropped, what others anchor at it would move to its
    /// virtual anchor, §6.1), this writes at every place `p` does (`places`), the join reads as
    /// this alone, and every write of `p` into a record it does not create, which its read does
    /// not show, is dead in the join (§4.8).
    pub fn supersedes(&self, p: &Fragment) -> bool {
        if self.has_any_reset() || p.has_any_reset() || creates_elements(p) || !p.places().is_subset(&self.places()) {
            return false;
        }
        let mut j = self.clone();
        j.join(p.clone());
        if j.read() != self.read() {
            return false;
        }
        let pw = p.winners();
        let mine: BTreeSet<Dot> = pw
            .iter()
            .filter_map(|w| match (w.path.as_slice(), w.kind) {
                ([.., Place::Entry(d) | Place::Item(d)], Kind::Created) => Some(d.clone()),
                ([.., Place::Elem(d), Place::In], Kind::Value) if w.stamp.dot == *d => Some(d.clone()),
                _ => None,
            })
            .collect();
        let jw = j.winners();
        pw.iter().filter(|w| w.path.iter().any(|s| matches!(s, Place::Entry(d) | Place::Item(d) | Place::Elem(d) if !mine.contains(d)))).all(|w| !jw.contains(&w))
    }
}

fn places(f: &Fragment, path: &mut Vec<At>, out: &mut BTreeSet<Vec<At>>) {
    let with = |path: &[At], s: At| {
        let mut p = path.to_vec();
        p.push(s);
        p
    };
    let meta = match f {
        Fragment::Bag(x) => Some(&x.meta),
        Fragment::Set(x) => Some(&x.meta),
        Fragment::Struct(x) => Some(&x.meta),
        Fragment::Enum(x) => Some(&x.meta),
        Fragment::Map(x) => Some(&x.meta),
        Fragment::Seq(x) => Some(&x.meta),
        Fragment::Register(_) | Fragment::Slots(_) => None,
    };
    if meta.is_some_and(|m| m.reset.is_some() || m.w.is_some()) {
        out.insert(path.clone());
    }
    match f {
        Fragment::Register(_) | Fragment::Slots(_) => {
            out.insert(path.clone());
        }
        Fragment::Bag(crate::fragment::Bag { elems, .. }) | Fragment::Set(crate::fragment::Set { elems, .. }) => out.extend(elems.keys().map(|d| with(path, At::Item(d.clone())))),
        Fragment::Seq(s) => {
            for (d, e) in s.elems() {
                for k in 0..e.span.max(1) {
                    out.insert(with(path, At::Item(Dot { src: d.src.clone(), ctr: d.ctr + k })));
                }
            }
        }
        Fragment::Map(m) => out.extend(m.entries.keys().map(|id| with(path, At::Key(id.key.clone())))),
        Fragment::Struct(s) => {
            for (k, x) in &s.fields {
                path.push(At::Field(*k));
                places(x, path, out);
                path.pop();
            }
        }
        Fragment::Enum(e) => {
            if e.case.is_some() {
                out.insert(path.clone());
            }
            for (k, x) in &e.payloads {
                path.push(At::Case(*k));
                places(x, path, out);
                path.pop();
            }
        }
    }
}

/// Whether `f` creates a sequence element anywhere.
fn creates_elements(f: &Fragment) -> bool {
    let inner = |x: Option<&Fragment>| x.is_some_and(creates_elements);
    match f {
        Fragment::Register(_) => false,
        Fragment::Slots(s) => s.slots.values().any(creates_elements),
        Fragment::Bag(crate::fragment::Bag { elems, .. }) | Fragment::Set(crate::fragment::Set { elems, .. }) => elems.values().any(|e| inner(e.frag.as_deref())),
        Fragment::Struct(s) => s.fields.values().any(creates_elements),
        Fragment::Enum(e) => e.payloads.values().any(creates_elements),
        Fragment::Map(m) => m.entries.values().any(|e| inner(e.frag.as_deref())),
        Fragment::Seq(s) => s.elems().iter().any(|(_, e)| e.created.is_some() || matches!(&e.content, SeqContent::Frag(x) if creates_elements(x))),
    }
}
