//! The writes that win in a fragment (spec/crdt.md §4.8): the one definition of supersession. A
//! write of `a` is dead in `a ⊔ b` iff it wins in `a` and not in `a ⊔ b`; retention dates bodies
//! from that set (spec/history.md §1).

use crate::fragment::{Elem, Fragment};
use crate::seq::SeqContent;
use crate::stamp::{Dot, Stamp};
use crate::walk::{Next, Rec, Sink, walk};
use std::collections::{BTreeMap, BTreeSet};

/// A step from a position into one inside it. A `Slots` position adds none: its slots are one
/// position.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    Field(u64),
    /// An enum payload, by case.
    Case(u64),
    /// A map entry, by dot alone: its records are one entry (§5.6).
    Entry(Dot),
    /// A set or bag element.
    Elem(Dot),
    /// A sequence element (one element of a range record).
    Item(Dot),
    /// The content of the entry or element above: below its own writes (its reset prunes it,
    /// its content's writes supersede none of its own).
    In,
    /// A set's value removal, beside its elements, by its record's dot (§5.5). Its reference and
    /// parts are payload, decided by copy order like a value (§4.1), never which write it is: so
    /// are a set element's value, so its register sits at `In` whatever it holds. Which elements
    /// a removal hides is read in the copies held as they join (`held::Held`).
    Gone(Dot),
}

/// Which write at a position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A position's, a map entry's or a set element's reset.
    Reset,
    /// A composite's explicit presence write.
    W,
    /// A register's write.
    Value,
    /// An enum's case write.
    Case,
    /// A map entry's or sequence element's creation.
    Created,
    /// A sequence element's position write (not its creation).
    Pos,
    /// A text element's deleted flag set (a delete).
    Delete,
    /// A text element's deleted flag cleared (an undelete): one register with `Delete`.
    Undelete,
    /// A list element's reset.
    ElemReset,
}

impl Kind {
    pub const ALL: [Kind; 9] = [Kind::Reset, Kind::W, Kind::Value, Kind::Case, Kind::Created, Kind::Pos, Kind::Delete, Kind::Undelete, Kind::ElemReset];
}

/// A write by position: path, kind and stamp. Values are not part of it (copies of one write
/// are one write).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Won {
    pub path: Vec<Place>,
    pub kind: Kind,
    pub stamp: Stamp,
}

/// The writes that win in a fragment (`Fragment::winners`), by position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Winners(BTreeMap<Vec<Place>, BTreeSet<(Kind, Stamp)>>);

/// Write `w` at position `path`.
fn won(path: &[Place], w: &(Kind, Stamp)) -> Won {
    Won { path: path.to_vec(), kind: w.0, stamp: w.1.clone() }
}

impl Winners {
    pub fn iter(&self) -> impl Iterator<Item = Won> + '_ {
        self.0.iter().flat_map(|(p, s)| s.iter().map(move |w| won(p, w)))
    }
    /// The writes here that do not win in `o`. A register write winning there wins as a reset at
    /// its own stamp too: it implies one (§5.1, §7), so a reset of that stamp (a copy, §4.1, of
    /// another encoding at the position) is no death.
    pub fn minus(&self, o: &Winners) -> BTreeSet<Won> {
        let mut out = BTreeSet::new();
        for (p, s) in &self.0 {
            let theirs = o.0.get(p);
            let wins = |w: &(Kind, Stamp)| theirs.is_some_and(|t| t.contains(w) || w.0 == Kind::Reset && t.contains(&(Kind::Value, w.1.clone())));
            out.extend(s.iter().filter(|w| !wins(w)).map(|w| won(p, w)));
        }
        out
    }
    pub fn contains(&self, w: &Won) -> bool {
        self.0.get(&w.path).is_some_and(|s| s.contains(&(w.kind, w.stamp.clone())))
    }
    pub fn extend(&mut self, o: Winners) {
        for (p, s) in o.0 {
            self.0.entry(p).or_default().extend(s);
        }
    }
}

/// Whether the write `kind` stamped `s`, `depth` steps down `w`'s path, supersedes `w` (§4.8), as a
/// winner beside it:
/// - with a greater stamp, the same kind at the same position (beaten as a register, case,
///   flag or position winner; a text element's delete and undelete are one flag register; an
///   element's creation is a position write too, and beats a text flag below it, the char
///   being one register over both, §5.7);
/// - with a greater stamp, a reset or a register write (it implies one, §5.1, §7) at or above
///   `w`, or a list element's reset above it: pruned;
/// - a delete at `w`'s own element stamped no earlier than `w` when `w` is its creation or an
///   undelete (a delete wins the flag on a tie).
pub(crate) fn supersedes(depth: usize, kind: Kind, s: &Stamp, w: &Won) -> bool {
    let same = depth == w.path.len();
    if same && kind == Kind::Delete && (w.kind == Kind::Created || w.kind == Kind::Undelete) {
        return *s >= w.stamp;
    }
    let flag = |k: Kind| matches!(k, Kind::Delete | Kind::Undelete);
    *s > w.stamp
        && match kind {
            Kind::Reset | Kind::Value => true,
            Kind::ElemReset => !same || w.kind == Kind::ElemReset,
            k => same && (k == w.kind || flag(k) && flag(w.kind) || k == Kind::Created && (w.kind == Kind::Pos || flag(w.kind))),
        }
}

/// Puts a write as §4.8 identifies it: an embedded char's creation (stamped `(s.ts,
/// Derived(s.dot), i)`) is register write `s` at the text's position (§7 The embedding is the
/// register's), whichever copies hold it.
fn identify<'p>(path: &'p [Place], kind: Kind, s: &Stamp) -> (&'p [Place], Kind, Stamp) {
    if kind == Kind::Created && s.dot.src.is_derived() {
        return (path.split_last().map_or(&[][..], |x| x.1), Kind::Value, Stamp { ts: s.ts, dot: s.dot.origin().clone() });
    }
    (path, kind, s.clone())
}

impl Winners {
    fn insert(&mut self, path: &[Place], kind: Kind, s: &Stamp) {
        let (path, kind, s) = identify(path, kind, s);
        match self.0.get_mut(path) {
            Some(at) => at.insert((kind, s)),
            None => self.0.entry(path.to_vec()).or_default().insert((kind, s)),
        };
    }
}

impl Sink for Winners {
    const WINNING: bool = true;
    const EXPAND: bool = true;
    fn put(&mut self, path: &[Place], kind: Kind, s: &Stamp) -> bool {
        self.insert(path, kind, s);
        false
    }
}

/// Every write held (`Fragment::held_writes`).
struct Held(Winners);

impl Sink for Held {
    const EXPAND: bool = true;
    fn put(&mut self, path: &[Place], kind: Kind, s: &Stamp) -> bool {
        self.0.insert(path, kind, s);
        false
    }
}

/// Every set or bag element record, to a callback (`Fragment::each_set_elem`).
struct Elems<'a>(&'a mut dyn FnMut(&[Place], &Dot, &Elem));

impl Sink for Elems<'_> {
    fn put(&mut self, _: &[Place], _: Kind, _: &Stamp) -> bool {
        false
    }
    fn rec(&mut self, path: &[Place], r: Rec<'_>) -> Next {
        if let Rec::Elem(d, e, _) = r {
            (self.0)(path, d, e);
        }
        Next::On
    }
}

/// How many write copies are carried.
struct Count(usize);

impl Sink for Count {
    const EXPAND: bool = true;
    fn put(&mut self, _: &[Place], _: Kind, _: &Stamp) -> bool {
        self.0 += 1;
        false
    }
}

impl Fragment {
    /// The writes that win here (§4.8), keyed by position (`Won`): every write the fragment
    /// holds, but
    /// - of a sequence element's position writes only the greatest (`cur`; its `prev` is
    ///   beaten), and only when it is not the creation's own (the creation is `Kind::Created`);
    /// - not a text element's creation under a delete (its record keeps it);
    /// - an embedded char's creation (§7: stamped `(s.ts, Derived(s.dot), i)`, with its own
    ///   position write) as register write `s` at the text's position: one write, whichever
    ///   copies hold it, dying with it, never by a delete;
    /// - of a map dot's records, the writes of their join (a write in one beaten at its position
    ///   by a write in another is dead, §5.6), the greatest reset and creation among them.
    ///
    /// Range records count per element. For a fragment in canonical form (a state or delta).
    pub fn winners(&self) -> Winners {
        let mut out = Winners::default();
        walk(self, &mut out);
        out
    }

    /// Every write the fragment holds, winning or not (§4.8 When: a write held supersedes
    /// whether or not it wins there): `winners` and the writes it leaves out, a creation's own
    /// position write but as the creation.
    pub fn held_writes(&self) -> Winners {
        let mut out = Held(Winners::default());
        walk(self, &mut out);
        out.0
    }

    /// Whether every element the fragment holds is found by its dot alone: structs, enums,
    /// registers and sequences all the way down, no map (read by key), set or bag (by value)
    /// nor a position in several encodings. A read of a part at such a fragment's positions
    /// (`positions_at`) holds what any reader of those elements reads.
    pub fn found_by_dot(&self) -> bool {
        match self {
            Fragment::Register(_) => true,
            Fragment::Struct(s) => s.fields.values().all(Fragment::found_by_dot),
            Fragment::Enum(e) => e.payloads.values().all(Fragment::found_by_dot),
            Fragment::Seq(s) => s.elems().iter().all(|(_, e)| match &e.content {
                SeqContent::Frag(x) => x.found_by_dot(),
                _ => true,
            }),
            Fragment::Bag(_) | Fragment::Set(_) | Fragment::Map(_) | Fragment::Slots(_) => false,
        }
    }

    /// Calls `f` with every set or bag element record the fragment holds, hidden or not: its
    /// set's position, its dot and the record.
    pub(crate) fn each_set_elem(&self, f: &mut dyn FnMut(&[Place], &Dot, &Elem)) {
        walk(self, &mut Elems(f));
    }

    /// How many write copies the fragment carries, winning or not: a sequence element's `prev`
    /// position write, a deleted text element's creation, and a write held in several records
    /// of one map dot once per record. Prune only drops, so a fragment is prune-stable (§3.3
    /// rule 7) iff prune leaves this count as it is.
    pub(crate) fn carried(&self) -> usize {
        let mut out = Count(0);
        walk(self, &mut out);
        out.0
    }
}
