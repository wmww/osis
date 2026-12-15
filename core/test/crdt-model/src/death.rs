//! Death of a write (spec/crdt.md §4.8), the writes a state holds and covering (spec/history.md §1), writes held without their value.
//! Each is stated over `writes::writes` (a fragment as the set of its writes) and join.
use crate::stamp::{Source, Stamp};
use crate::state::{drop_deleted_chars, Content, Frag};
use crate::writes::{writes, Name, Step};
use std::collections::BTreeSet;

/// A write's identity (§4.8): its position, kind and stamp; a map entry is its dot, whichever of the dot's records
/// (§5.6) holds the copy.
pub fn key(n: &Name) -> Name {
    n.iter().map(|s| if let Step::Record(d, _) = s { Step::Record(d.clone(), None) } else { s.clone() }).collect()
}

/// The stamp of a write by name.
pub fn stamp(n: &Name) -> &Stamp {
    match n.last() {
        Some(Step::Reset(s) | Step::Gone(s) | Step::W(s) | Step::Write(s) | Step::Case(s) | Step::Created(s) | Step::Pos(s) | Step::Flag(s)) => s,
        _ => panic!("a write's name ends with its stamp"),
    }
}

/// Every write of `f` by `key`.
pub fn keys(f: &Frag) -> BTreeSet<Name> {
    writes(f).iter().map(|(n, _)| key(n)).collect()
}

/// The winning writes of `f` (§4.8) by `key`: what it holds after pruning but a sequence element's position writes
/// other than `cur` (when that is not the creation's own) and a text element's creation (not an embedded char's)
/// while its winning flag is a delete. Of a map dot's records pruning keeps the writes of their join.
pub fn winning(f: &Frag) -> BTreeSet<Name> {
    fn only(f: &mut Frag) {
        match f {
            Frag::Register { .. } => {}
            Frag::Slots { reg, slots } => {
                reg.iter_mut().for_each(|r| only(r));
                slots.values_mut().for_each(only);
            }
            Frag::Bag { elems, .. } => elems.values_mut().filter_map(|e| e.frag.as_deref_mut()).for_each(only),
            // a value removal wins while held; an element it hides does not (§5.5)
            Frag::Set { elems, .. } => {
                let hidden: Vec<bool> = elems.iter().map(|(d, e)| crate::state::hidden(d, e, elems)).collect();
                for (e, h) in elems.values_mut().zip(hidden) {
                    if h {
                        e.frag = None;
                    }
                    e.frag.as_deref_mut().into_iter().for_each(only);
                }
            }
            Frag::Struct { fields, .. } | Frag::Enum { payloads: fields, .. } => fields.values_mut().for_each(only),
            Frag::Map { entries, .. } => entries.values_mut().filter_map(|e| e.frag.as_deref_mut()).for_each(only),
            Frag::Seq { text, elems, .. } => {
                for (d, el) in elems.iter_mut() {
                    el.pos.truncate(1);
                    let deleted = matches!((&el.deleted, &el.created), (Some((s, true)), Some((c, _))) if s >= c);
                    // a text flag write below the creation is beaten by it (§5.7), as `prev` is
                    if *text && matches!((&el.deleted, &el.created), (Some((s, _)), Some((c, _))) if s < c) {
                        el.deleted = None;
                        el.undel = None;
                    }
                    if *text && deleted && !matches!(d.source, Source::Derived(_)) {
                        el.created = None;
                        el.pos.retain(|p| p.0.dot != *d);
                        if matches!(el.content, Content::Char(_)) {
                            el.content = Content::None;
                        }
                    }
                    if let Content::Frag(x) = &mut el.content {
                        only(x);
                    }
                }
            }
        }
    }
    let mut g = f.clone();
    g.prune(None);
    only(&mut g);
    keys(&g)
}

/// Whether write `s` supersedes write `w` (§4.8): `w` wins alone and not in `w ⊔ s`. Both are single writes
/// (`writes::writes`).
pub fn supersedes(s: &Frag, w: &Frag) -> bool {
    let Some(n) = winning(w).into_iter().next() else { return false };
    let mut j = w.clone();
    j.join(s.clone());
    !winning(&j).contains(&n)
}

/// Whether a state holds write `n` by dot (spec/history.md §1 live write), given the state's `keys`: the write
/// itself (a sequence element's creation only while its record holds it, not a record left for others' writes).
pub fn holds(state_keys: &BTreeSet<Name>, n: &Name) -> bool {
    state_keys.contains(&key(n))
}

/// Canonical bytes of a fragment (§3.3): its wire encoding, deleted chars dropped.
pub fn canonical(f: &Frag) -> Vec<u8> {
    let mut g = f.clone();
    drop_deleted_chars(&mut g);
    crate::wire::encode_delta(&g, [0; 16], &mut crate::wire::Ctx::new(0, Source::session(0, 0), 1))
}

/// spec/history.md §5 Covered: joining `body` into `snap` leaves `snap`'s canonical bytes unchanged.
pub fn covers(snap: &Frag, body: &Frag) -> bool {
    let mut a = snap.clone();
    a.prune(None);
    let mut j = a.clone();
    j.join(body.clone());
    canonical(&a) == canonical(&j)
}
