//! Superseded parts (spec/sync-compaction.md §2): when a later part of an author makes an earlier
//! one of its own redundant, judged by the two fragments alone. Its reference: crdt-model's
//! `supersede` (`superseded_parts_change_no_read`).

use crate::fragment::Fragment;
use crate::seq::SeqContent;
use crate::winners::{Kind, Place};

impl Fragment {
    /// Whether this part supersedes part `p` of the same author stamped before it (spec/sync-compaction.md §2
    /// Superseded parts, the fragments' share): neither writes a reset (`has_any_reset`), `p`
    /// creates no record (a map entry, set, bag or sequence element: a record is addressed by its
    /// dot, so dropped with its creation it would take with it what others write into it, and stay
    /// live in the join beside a removal written where it was dropped), this writes at every place
    /// `p` does (`places`), the join reads as this alone, and every write of `p` (each into a record
    /// it does not create), which its read does not show, is dead in the join (§4.8).
    pub fn supersedes(&self, p: &Fragment) -> bool {
        if self.has_any_reset() || p.has_any_reset() || creates_elements(p) || !p.places().is_subset(&self.places()) {
            return false;
        }
        let pw = p.winners();
        let creates = pw.iter().any(|w| match (w.path.as_slice(), w.kind) {
            ([.., Place::Entry(_) | Place::Item(_)], Kind::Created) => true,
            ([.., Place::Elem(d), Place::In], Kind::Value) => w.stamp.dot == *d,
            _ => false,
        });
        if creates {
            return false;
        }
        let mut j = self.clone();
        j.join(p.clone());
        if j.read() != self.read() {
            return false;
        }
        let jw = j.winners();
        pw.iter().filter(|w| w.path.iter().any(|s| matches!(s, Place::Entry(_) | Place::Item(_) | Place::Elem(_)))).all(|w| !jw.contains(&w))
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
