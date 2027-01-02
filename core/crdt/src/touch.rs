//! The positions a fragment writes at (`Place` paths), taken no deeper than the first record (a
//! map entry, a sequence, set or bag element) or position of several encodings on the way: what
//! lies below one is that position's. `touches`: as undo reads the state before a commit there
//! (spec/crdt.md §4.8 Which write, spec/history.md §14; the engine's undo index): an undo reads
//! it only at the delta's positions and the presence of the composites above them
//! (`undo::undo_at`). `Fragment::places`: a map's by key, as a later part supersedes an earlier
//! (`supersede`).

use crate::fragment::Fragment;
use crate::stamp::Stamp;
use crate::walk::{Next, Rec, Sink, walk};
use crate::winners::{Kind, Place};
use std::collections::BTreeSet;

/// The positions written, a keyed map record's by its key alone (`by_key`) or as `touches` says.
struct Touches {
    out: Vec<Vec<Place>>,
    by_key: bool,
}

impl Sink for Touches {
    const EXPAND: bool = true;
    fn put(&mut self, path: &[Place], _: Kind, _: &Stamp) -> bool {
        self.out.push(path.to_vec());
        false
    }
    fn rec(&mut self, path: &[Place], r: Rec<'_>) -> Next {
        let key = match r {
            Rec::Entry(id, _) => id.key.clone().map(Place::Key),
            _ => None,
        };
        let mut under = |steps: &[Place]| self.out.push([path, steps].concat());
        match key {
            Some(k) if self.by_key => under(&[k]),
            Some(k) => {
                under(&[r.step()]);
                under(&[k, r.step()]);
            }
            None => under(&[r.step()]),
        }
        Next::Past
    }
    fn slots(&mut self, path: &[Place]) -> bool {
        self.out.push(path.to_vec());
        false
    }
}

fn written(f: &Fragment, by_key: bool) -> Vec<Vec<Place>> {
    let mut t = Touches { out: Vec::new(), by_key };
    walk(f, &mut t);
    t.out
}

/// Every position `f` writes (unsorted; duplicates possible). A map record keyed `k` of dot `d`
/// gives `[.., Entry(d)]` and `[.., Key(k), Entry(d)]`, so a key's positions name its records'
/// dots.
pub fn touches(f: &Fragment) -> Vec<Vec<Place>> {
    written(f, false)
}

/// Each composite position `f` writes at or below, down to the first record as `touches` goes, with its encoding: one written in
/// another too may read as that (spec/crdt.md §7), and then hides what is written below it.
pub fn shapes(f: &Fragment) -> Vec<(Vec<Place>, crate::Encoding)> {
    fn at(f: &Fragment, path: &[Place], out: &mut Vec<(Vec<Place>, crate::Encoding)>) {
        match f {
            Fragment::Register(_) => return,
            Fragment::Slots(s) => return s.slots.values().for_each(|f| at(f, path, out)),
            Fragment::Struct(s) => s.fields.iter().for_each(|(id, f)| at(f, &[path, &[Place::Field(*id)]].concat(), out)),
            Fragment::Enum(e) => e.payloads.iter().for_each(|(id, f)| at(f, &[path, &[Place::Case(*id)]].concat(), out)),
            _ => {}
        }
        out.push((path.to_vec(), f.encoding()));
    }
    let mut out = Vec::new();
    at(f, &[], &mut out);
    out
}

/// Whether `f` moves a sequence element. Where one stood before is told by the whole sequence, not by the writes on it: other
/// elements' moves decide whether its latest counted (spec/crdt.md §6.2).
pub fn moves(f: &Fragment) -> bool {
    struct Moves;
    impl Sink for Moves {
        fn put(&mut self, _: &[Place], kind: Kind, _: &Stamp) -> bool {
            kind == Kind::Pos
        }
    }
    walk(f, &mut Moves)
}

impl Fragment {
    /// The positions this fragment writes at, a keyed map record's by its key alone.
    pub fn places(&self) -> BTreeSet<Vec<Place>> {
        written(self, true).into_iter().collect()
    }
}

/// Whether `f` is present (§4.3) at `path`, a path of struct fields and enum cases: `false`
/// where nothing is there; `None` where a step meets another encoding (a `Slots` position, a
/// conflicting write), which only the whole state answers.
pub fn present_at(f: &Fragment, path: &[Place]) -> Option<bool> {
    let mut f = f;
    for p in path {
        let next = match (f, p) {
            (Fragment::Struct(x), Place::Field(id)) => x.fields.get(id),
            (Fragment::Enum(x), Place::Case(id)) => x.payloads.get(id),
            _ if f.is_empty() => return Some(false),
            _ => return None,
        };
        let Some(n) = next else { return Some(false) };
        f = n;
    }
    Some(f.present())
}
