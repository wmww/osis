//! A part's members and hops (spec/permissions.md §1.4 Path): one definition read by the walk
//! (which interns the grants) and by content.

use osis_base::format::PathMarks;
use osis_base::{Actor, KeyActorId, Tid};
use std::collections::{BTreeMap, BTreeSet};

/// Each known record's actor, by thing: its mint admin or the key it holds.
pub trait Mint {
    fn actor_of(&self, t: &Tid) -> Option<Actor>;
    /// The count of records.
    fn count(&self) -> usize;
}

impl Mint for BTreeMap<Tid, Actor> {
    fn actor_of(&self, t: &Tid) -> Option<Actor> {
        self.get(t).copied()
    }
    fn count(&self) -> usize {
        self.len()
    }
}

impl Mint for osis_base::flat::Map<Tid, Actor> {
    fn actor_of(&self, t: &Tid) -> Option<Actor> {
        self.get(t).copied()
    }
    fn count(&self) -> usize {
        self.len()
    }
}

/// What a part's stated path gives it to rest on.
#[derive(Clone, Debug, Default)]
pub(crate) struct Shape {
    /// Its members name no thing twice, its marks are valid, and a grant write's actor is not
    /// its target.
    pub well: bool,
    /// A self-removal: a grant write whose path ends at the actor of the grant it sets, or a key
    /// lowering its own grant on the thing it signs as, acting as that thing.
    pub leave: bool,
    /// What it rests on in order: its key hop (key, author), then its path's grants; none where
    /// not `well`, and none for a key lowering its own grant (it rests on that grant alone).
    pub hops: Vec<(Actor, Tid)>,
}

/// The grants joining consecutive members `p`, `q` (spec/permissions.md §1.4 Hops): the record grants
/// from `p` down to `q` where `p` is on `q`'s record chain, else their direct grant. A record
/// holding a key ends the chain; a record cycle (none where tids hash their records) ends once
/// the descent is longer than `mint`.
pub(crate) fn joins(mint: &(impl Mint + ?Sized), p: Tid, q: Tid) -> Vec<(Actor, Tid)> {
    let mut down = vec![];
    let mut t = q;
    while let Some(Actor::Thing(m)) = mint.actor_of(&t) {
        down.push((Actor::Thing(m), t));
        if m == p {
            down.reverse();
            return down;
        }
        if down.len() > mint.count() {
            break;
        }
        t = m;
    }
    vec![(Actor::Thing(p), q)]
}

/// The shape of a part signed by `key` as `author` on `on` along `path` marking the hops
/// `direct`; `actor` for a grant write (spec/permissions.md §1.4 Path). Members are
/// [S, A1..Ak, T]; [S] where S acts as itself (T is S, nothing listed); a self-removal's end at its
/// actor. A key's grant on S written by that key acting as S is its self-removal: it states no
/// hop. Every other part rests on its key hop (key, S) first, then each consecutive pair's
/// joining grants. A hop marked direct is its pair's direct grant; a mark on a hop not otherwise
/// read as a descent of two steps or more, or past the members, leaves the part not `well`
/// (Direct mark), as does a member named twice or a grant write whose actor is its target.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape(mint: &(impl Mint + ?Sized), key: KeyActorId, author: Tid, path: &[Tid], direct: PathMarks, on: Tid, actor: Option<Actor>, grant_class: bool) -> Shape {
    let itself = path.is_empty() && on == author;
    let own_hop = grant_class && itself && actor == Some(Actor::Key(key));
    let last = *path.last().unwrap_or(&author);
    let leave = own_hop || actor == Some(Actor::Thing(last));
    let marked = |j: usize| j < PathMarks::BITS as usize && direct >> j & 1 == 1;
    let mut members = vec![author];
    members.extend(path);
    if !leave && !itself {
        members.push(on);
    }
    let mut well = members.iter().collect::<BTreeSet<_>>().len() == members.len() && actor != Some(Actor::Thing(on));
    // no mark past the hops
    well &= (members.len() - 1..PathMarks::BITS as usize).all(|j| !marked(j));
    // Invariant: every part but a key's lowering of its own grant rests on its key hop first, so
    // a key holding no grant on S (a stranger's, one removed, one never granted) gives nothing as
    // S whatever path it states (`hand_content::a_key_hops_grant_is_a_grant_like_any`). The key is the
    // one that signed: the caller hands the key the commit's signature was checked against.
    let mut hops = vec![(Actor::Key(key), author)];
    for (j, pair) in members.windows(2).enumerate() {
        if let [a, b] = pair {
            let down = joins(mint, *a, *b);
            if !marked(j) {
                hops.extend(down);
            } else if down.len() >= 2 {
                hops.push((Actor::Thing(*a), *b));
            } else {
                well = false;
            }
        }
    }
    if !well || own_hop {
        hops.clear();
    }
    Shape { well, leave, hops }
}
