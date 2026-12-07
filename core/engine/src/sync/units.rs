//! The node closure (spec/sync-set.md §2): what the walk from the node root by strongs reaches,
//! each thing held as the node's role there gives it (read, kept unread, or a stub), and the
//! stubs the node follows to judge that role.
//!
//! One structure holds it (`Closure`): a spanning tree over vertices rooted at the node root, a
//! vertex a thing reached by a strong (`Kind::Reach`) or a thing followed as a stub alone
//! (`Kind::Stub`). A vertex's out-list (`given_by`) is what the walk takes from it: from a thing
//! held read (the node root among them), each target of its strongs whose record the node holds;
//! from every vertex whose record is held, a stub included, its record chain up to its first
//! sharing point and the holders at sync or above on its roster whose record is held, as stubs.
//! A strong's target or a holder whose record is not held is wanted (`unknown`). A reached
//! thing's class (`Class`, `class_of`) is the node's role there with the secret it gives: read,
//! kept unread, else a stub; a thing kept unread or a stub gives no strong. So the node closure is
//! every reached thing held read or kept unread, and every other held thing is a stub.
//!
//! Work follows change (spec/sync-set.md §2 Cost): each held vertex's grant to each target of its
//! strongs, and each reached vertex's class, is followed by an `Effects` key, due when what its
//! judgement read moved (records, roles, secrets, the class); a strong appearing or going is told
//! by the reference index (`note_row`). A settle at each transaction's end diffs the due grants on
//! the tree. A grant added costs what it brings in. A grant removed that is no tree grant costs
//! O(1); a tree grant removed runs two searches in step, stopping at the first answer
//! (notes/reference-models.md (held-model strong_tree), P5 counts): the removed target's other
//! referrers walked up their tree paths (one outside the target's subtree re-attaches it), and the
//! target's subtree, which once whole re-attaches each member a held referrer outside it still
//! reaches, and what that reaches, and drops the rest. So a removal costs at most twice the
//! smaller search, never the target's fan-in from outside its subtree.

use crate::engine::journal::{JMap, JSet, JSetMap, Journaled};
use crate::engine::{Core, Engine, Tx};
use crate::error::Result;
use osis_base::memo::Effects;
use osis_base::{RefKind, Role, Tid};
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

/// How a vertex holds its thing: reached by a strong of a thing held read, or followed as a stub
/// alone (a reached thing's record chain, a holder the node reads through).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Reach,
    Stub,
}

/// A vertex of the walk.
pub type Vx = (Kind, Tid);

/// How the node holds a thing (spec/sync-set.md §2 Node closure).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// At read or above with a read secret: the walk goes on from its strongs.
    Read,
    /// At sync with a sync secret of it: its kept unit, the walk stops.
    Kept,
    /// Its role entries alone (spec/sync-set.md §2 Stubs).
    Stub,
}

/// A spanning tree over held vertices rooted at the node root, its grants the closure's out-lists
/// (`Grants`). Two follow the same out-lists: the node closure's, and the sync set's, where a
/// grant on a thing sourced at another node leads nowhere (spec/sync-set.md §4).
#[derive(Clone, Debug, Default)]
struct Tree {
    /// The held vertices.
    vx: JSet<Vx>,
    /// Each held vertex but the root: the referrer it hangs from.
    parent: JMap<Vx, Vx>,
    children: JSetMap<Vx, Vx>,
    /// Per held thing, the kinds of its held vertices.
    held: JSetMap<Tid, Kind>,
}

impl Journaled for Tree {
    type Mark = [usize; 4];
    fn commit(&mut self) {
        self.vx.commit();
        self.parent.commit();
        self.children.commit();
        self.held.commit();
    }
    fn mark(&mut self) -> Self::Mark {
        [self.vx.mark(), self.parent.mark(), self.children.mark(), self.held.mark()]
    }
    fn rollback_to(&mut self, m: Self::Mark) {
        self.vx.rollback_to(m[0]);
        self.parent.rollback_to(m[1]);
        self.children.rollback_to(m[2]);
        self.held.rollback_to(m[3]);
    }
    fn name(&mut self, name: &'static str) {
        self.held.name(name);
    }
    #[cfg(test)]
    fn contents(&self) -> String {
        self.vx.contents()
    }
}

/// The grants a tree follows: the held vertices' out-lists, a grant on a vertex of a thing of
/// `away` leading nowhere.
#[derive(Clone, Copy)]
struct Grants<'a> {
    out: &'a JSetMap<Vx, Vx>,
    inn: &'a JSetMap<Vx, Vx>,
    away: Option<&'a JSet<Tid>>,
    root: Vx,
}

impl Grants<'_> {
    /// Whether a grant on `v` leads to it.
    fn admits(&self, v: &Vx) -> bool {
        *v == self.root || self.away.is_none_or(|c| !c.contains(&v.1))
    }
}

/// The node closure as a spanning tree over vertices (module doc), and the sync set's tree over
/// the same out-lists. Journaled: a failed transaction undoes its changes; derived, so an open
/// builds it again.
#[derive(Clone, Debug, Default)]
pub struct Closure {
    /// The node closure's tree.
    tree: Tree,
    /// The sync set's tree (`settle_synced`): what the walk reaches through no thing of `away`.
    synced: Tree,
    /// Each held vertex's out-list as last settled.
    out: JSetMap<Vx, Vx>,
    /// Per vertex, the held vertices whose out-list holds it.
    inn: JSetMap<Vx, Vx>,
    /// Out-list grants added or removed since the sync set's tree followed them.
    moved: JSet<(Vx, Vx)>,
    /// Strongs that appeared or went since the last settle, per target its sources (`note_row`):
    /// by target, as `targeted` reads one target's.
    rows: JSetMap<Tid, Tid>,
    /// Per thing, the held vertices of a thing held read whose strong reaches it, as last judged.
    targeted: JSetMap<Tid, Vx>,
    /// Per thing whose record the node does not hold, the held vertices whose strong reaches it
    /// (`false`) or whose thing's roster names it a holder at sync or above (`true`), as last
    /// judged: each awaits the record (spec/commits.md §4 Records), which decides what the thing
    /// brings in, so a record blob's record of it is learned (`apply::waits::awaits_record`); the
    /// thing is wanted (spec/sync-set.md §2).
    unknown: JSetMap<Tid, (Vx, bool)>,
    /// Per held vertex, the holders on its thing's roster whose record is not held (`unknown`),
    /// as last judged.
    wanted_holders: JSetMap<Vx, Tid>,
    /// Per held reached thing, its class as last judged (`class_of`).
    class: JMap<Tid, Class>,
    /// The things held read now.
    read: JSet<Tid>,
    /// The things that left the node closure and are not released yet, each with the class it
    /// was held at when it left (`Engine::left_closure`).
    left: JMap<Tid, Class>,
    /// The things sourced at another node whose paths the sync set's walk takes not
    /// (`Engine::set_sourced`, spec/sync-set.md §4).
    away: JSet<Tid>,
    /// Per out-list grant (vertex, given vertex), the targets of the vertex's references giving it
    /// (`given_by`): several references may give one vertex (a record chain's stub by several
    /// things whose record chains pass through it), which goes with the last of them.
    by: JSetMap<(Vx, Vx), Tid>,
    /// Per (vertex, target), what its grant gives as last settled (`by` read back).
    gave: JMap<(Vx, Tid), BTreeSet<Vx>>,
}


/// A grant followed: a held vertex and a target of its thing's references, or the vertex's own
/// thing for the holders it is read through (`given_by`).
type Grant = (Vx, Tid);

/// The follower of each held vertex's grants and each reached vertex's class (`Closure`),
/// outside the journal: a rollback moves the stamps of what it restores, and `reset` follows
/// every held vertex afresh.
#[derive(Clone)]
pub(crate) struct Follow {
    fx: Effects<Grant, BTreeSet<Vx>>,
    cls: Effects<Tid, Class>,
    reset: bool,
    /// A settle ran in the open transaction: a rollback of it undoes what the follower acted on.
    acted: bool,
    /// Per thing a vertex of which the running settle dropped, the class it was held at.
    gone: std::collections::BTreeMap<Tid, Class>,
    /// The grants followed before this settle's refollow (`reset` after a rollback), so a grant
    /// is new only when neither follows it (`refetch`). `known` false: an open's first settle,
    /// whose grants are all old (a refetch was durable before the transaction adding its strong).
    before: Option<Effects<Grant, BTreeSet<Vx>>>,
    known: bool,
}

impl Default for Follow {
    fn default() -> Follow {
        Follow { fx: Effects::new("closure: grants"), cls: Effects::new("closure: classes"), reset: true, acted: false, gone: Default::default(), before: None, known: false }
    }
}

impl Follow {
    /// A rollback: when it undoes a settle of the open transaction, every held vertex is
    /// followed afresh, O(the node closure). A rollback of what ran before the settle (a step, a
    /// refused write) leaves the follower right: what it restores stamps what it read.
    pub(crate) fn rolled_back(&mut self) {
        if std::mem::take(&mut self.acted) {
            self.reset = true;
        }
    }

    /// The open transaction committed.
    pub(crate) fn committed(&mut self) {
        self.acted = false;
    }
}

impl Journaled for Closure {
    type Mark = ([usize; 4], [usize; 4], [usize; 13]);
    fn commit(&mut self) {
        self.targeted.commit();
        self.unknown.commit();
        self.wanted_holders.commit();
        self.tree.commit();
        self.synced.commit();
        self.out.commit();
        self.inn.commit();
        self.moved.commit();
        self.rows.commit();
        self.class.commit();
        self.read.commit();
        self.left.commit();
        self.away.commit();
        self.by.commit();
        self.gave.commit();
    }
    fn mark(&mut self) -> Self::Mark {
        (self.tree.mark(), self.synced.mark(), [self.out.mark(), self.inn.mark(), self.moved.mark(), self.rows.mark(), self.class.mark(), self.left.mark(), self.away.mark(), self.unknown.mark(), self.targeted.mark(), self.by.mark(), self.gave.mark(), self.read.mark(), self.wanted_holders.mark()])
    }
    fn rollback_to(&mut self, (t, s, m): Self::Mark) {
        self.tree.rollback_to(t);
        self.synced.rollback_to(s);
        self.out.rollback_to(m[0]);
        self.inn.rollback_to(m[1]);
        self.moved.rollback_to(m[2]);
        self.rows.rollback_to(m[3]);
        self.class.rollback_to(m[4]);
        self.left.rollback_to(m[5]);
        self.away.rollback_to(m[6]);
        self.unknown.rollback_to(m[7]);
        self.targeted.rollback_to(m[8]);
        self.by.rollback_to(m[9]);
        self.gave.rollback_to(m[10]);
        self.read.rollback_to(m[11]);
        self.wanted_holders.rollback_to(m[12]);
    }
    fn name(&mut self, _name: &'static str) {
        self.tree.name("index: closure held");
        self.synced.name("index: sync set held");
        self.class.name("index: closure class");
        self.read.name("index: closure read");
        self.left.name("index: closure left");
        self.away.name("index: closure sourced away");
        self.targeted.name("index: closure targeted");
        self.unknown.name("index: closure unknown");
    }
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{} {} {} {}", self.tree.contents(), self.synced.contents(), self.out.contents(), self.left.contents())
    }
}

impl Tree {
    fn is_held(&self, v: &Vx) -> bool {
        self.vx.contains(v)
    }

    fn set_parent(&mut self, x: Vx, p: Vx) {
        if let Some(old) = self.parent.insert(x, p) {
            self.children.remove(&old, &x);
        }
        self.children.insert(p, x);
    }

    /// `x` held, hanging from `p` (none: the root).
    fn hold(&mut self, x: Vx, p: Option<Vx>) {
        if let Some(p) = p {
            self.set_parent(x, p);
        }
        self.vx.insert(x);
        self.held.insert(x.1, x.0);
    }

    /// `x` held no more.
    fn drop_vertex(&mut self, x: Vx) {
        if let Some(p) = self.parent.remove(&x) {
            self.children.remove(&p, &x);
        }
        for c in self.children.get(&x).cloned().unwrap_or_default() {
            self.children.remove(&x, &c);
        }
        self.vx.remove(&x);
        self.held.remove(&x.1, &x.0);
    }

    /// `w`'s tree grant went (module doc): the two searches in step; then `w` hangs from another
    /// held referrer, or its subtree is re-attached where held referrers outside it reach. The
    /// rest is returned for the caller to drop.
    fn detach(&mut self, g: Grants<'_>, w: Vx) -> BTreeSet<Vx> {
        if let Some(p) = self.parent.remove(&w) {
            self.children.remove(&p, &w);
        }
        // search A: each other referrer's tree path, up to the root (outside) or to `w` (below)
        let mut last_ref: Option<Vx> = None;
        let mut at: Option<(Vx, Vx)> = None;
        let mut a_live = g.admits(&w);
        // search B: `w`'s subtree
        let mut sub: Vec<Vx> = vec![w];
        let mut sub_set: BTreeSet<Vx> = BTreeSet::from([w]);
        let mut pending: VecDeque<Vx> = VecDeque::new();
        let mut expanding = 0;
        loop {
            if a_live {
                osis_base::costs::count("closure: removal steps", 1);
                match at {
                    None => {
                        // the next referrer, read one at a time: never a copy of `w`'s fan-in
                        let next = g.inn.get(&w).and_then(|s| match last_ref {
                            None => s.iter().next().copied(),
                            Some(l) => s.range((std::ops::Bound::Excluded(l), std::ops::Bound::Unbounded)).next().copied(),
                        });
                        match next {
                            Some(r) => {
                                at = self.is_held(&r).then_some((r, r));
                                last_ref = Some(r);
                            }
                            None => a_live = false,
                        }
                    }
                    Some((_, c)) if c == w => at = None,
                    Some((r, c)) if c == g.root => {
                        // `r` is outside `w`'s subtree: `w` hangs from it, its subtree as it was
                        self.set_parent(w, r);
                        return BTreeSet::new();
                    }
                    Some((r, c)) => at = self.parent.get(&c).map(|p| (r, *p)),
                }
            }
            // one step of B
            osis_base::costs::count("closure: removal steps", 1);
            match pending.pop_front() {
                Some(c) => {
                    if sub_set.insert(c) {
                        sub.push(c);
                    }
                }
                None => match sub.get(expanding) {
                    Some(x) => {
                        pending.extend(self.children.get(x).into_iter().flatten().copied());
                        expanding += 1;
                    }
                    None => break,
                },
            }
        }
        // the subtree whole: re-attach what a held referrer outside it still reaches
        let mut q = VecDeque::new();
        for x in sub.iter().filter(|x| g.admits(x)) {
            for r in g.inn.get(x).into_iter().flatten() {
                osis_base::costs::count("closure: removal steps", 1);
                if !sub_set.contains(r) && self.is_held(r) {
                    q.push_back((*x, *r));
                    break;
                }
            }
        }
        let mut rest = sub_set;
        for (x, _) in &q {
            rest.remove(x);
        }
        while let Some((x, r)) = q.pop_front() {
            self.set_parent(x, r);
            for y in g.out.get(&x).into_iter().flatten() {
                osis_base::costs::count("closure: removal steps", 1);
                if g.admits(y) && rest.remove(y) {
                    q.push_back((*y, x));
                }
            }
        }
        for x in &rest {
            osis_base::costs::count("closure: dropped", 1);
            self.drop_vertex(*x);
        }
        rest
    }
}

/// A tree grown by `spread`: how a vertex is held, and the out-list it follows once held.
trait Grow {
    fn grown(&self) -> &Tree;
    fn hold(&mut self, x: Vx, p: Vx);
    /// The vertices `x`'s out-list leads to (`x` just held).
    fn out(&mut self, x: Vx) -> Result<Vec<Vx>>;
}

/// Holds each of `fresh` (vertex, referrer) not held yet, and what it reaches.
fn spread(g: &mut impl Grow, fresh: Vec<(Vx, Vx)>) -> Result<()> {
    let mut q: VecDeque<(Vx, Vx)> = fresh.into();
    while let Some((x, p)) = q.pop_front() {
        if g.grown().is_held(&x) {
            continue;
        }
        g.hold(x, p);
        for w in g.out(x)? {
            if !g.grown().is_held(&w) {
                q.push_back((w, x));
            }
        }
    }
    Ok(())
}

/// The sync set's tree grown over the out-lists as they stand.
struct GrowSynced<'a>(&'a mut Closure, Vx);

impl Grow for GrowSynced<'_> {
    fn grown(&self) -> &Tree {
        &self.0.synced
    }
    fn hold(&mut self, x: Vx, p: Vx) {
        self.0.synced.hold(x, Some(p));
    }
    fn out(&mut self, x: Vx) -> Result<Vec<Vx>> {
        let cl = &*self.0;
        let g = Grants { out: &cl.out, inn: &cl.inn, away: Some(&cl.away), root: self.1 };
        let out: Vec<Vx> = cl.out.get(&x).into_iter().flatten().filter(|y| g.admits(y)).copied().collect();
        osis_base::costs::count("closure: synced grants", out.len() as u64);
        Ok(out)
    }
}

impl Closure {
    /// How the node holds `t` now: a reached thing by its class, a stub alone as a stub; none
    /// where it holds `t` not at all.
    pub(crate) fn class(&self, t: &Tid) -> Option<Class> {
        let ks = self.tree.held.get(t)?;
        if ks.contains(&Kind::Reach) {
            return Some(self.class.get(t).copied().unwrap_or(Class::Stub));
        }
        (!ks.is_empty()).then_some(Class::Stub)
    }

    /// Whether the walk reaches `t` by a strong and holds it as a stub (spec/sync-set.md §2 Node
    /// closure: its record held, the node's role below what reading or keeping it needs).
    pub(crate) fn reached_stub(&self, t: &Tid) -> bool {
        self.tree.held.get(t).is_some_and(|ks| ks.contains(&Kind::Reach)) && self.class(t) == Some(Class::Stub)
    }

    /// Whether the node closure holds `t`: read or kept unread.
    pub(crate) fn holds(&self, t: &Tid) -> bool {
        matches!(self.class(t), Some(Class::Read | Class::Kept))
    }

    /// Whether the node holds `t` as a stub alone (spec/sync-set.md §2 Stubs): the node closure
    /// does not hold `t`, nor holds it leaving (kept as it was until released, spec/sync-set.md
    /// §3 Release).
    pub(crate) fn stub_only(&self, t: &Tid) -> bool {
        self.class(t) == Some(Class::Stub) && !self.leaving(t)
    }

    /// Whether `t` left the node closure and is not released.
    fn leaving(&self, t: &Tid) -> bool {
        self.left.contains_key(t)
    }

    /// The class `t` was held at when it left the node closure, while not released.
    pub(crate) fn left_at(&self, t: &Tid) -> Option<Class> {
        self.left.get(t).copied()
    }

    /// The things on `t`'s path in the node closure's tree, from `t` up to the node root.
    pub(crate) fn path_of(&self, t: &Tid) -> Vec<Tid> {
        let mut out = vec![*t];
        let mut at = (Kind::Reach, *t);
        while let Some(p) = self.tree.parent.get(&at) {
            if out.contains(&p.1) {
                break;
            }
            out.push(p.1);
            at = *p;
        }
        out
    }

    /// Whether the node holds `t` at all: in the node closure or as a stub.
    pub(crate) fn holds_any(&self, t: &Tid) -> bool {
        self.tree.held.get(t).is_some_and(|ks| !ks.is_empty())
    }

    /// Whether the node reads `t`: holds it read, or held it read when it left and has not
    /// released it.
    pub(crate) fn reads(&self, t: &Tid) -> bool {
        self.read.contains(t) || self.left.get(t) == Some(&Class::Read)
    }

    /// Whether `t` is kept unread now (spec/sync-set.md §2).
    pub(crate) fn kept(&self, t: &Tid) -> bool {
        self.class(t) == Some(Class::Kept)
    }

    /// The node closure's tree parent of held vertex `v` (none for the root).
    #[cfg(debug_assertions)]
    fn parent_of(&self, v: &Vx) -> Option<&Vx> {
        self.tree.parent.get(v)
    }

    /// Notes whether `v`'s strong to `t` counts for `targeted`; whether `t` lost its last.
    fn set_targeted(&mut self, t: Tid, v: Vx, on: bool) -> bool {
        let set = |c: &Closure| c.targeted.get(&t).is_some_and(|v| !v.is_empty());
        let was = set(self);
        match on {
            true => drop(self.targeted.insert(t, v)),
            false => drop(self.targeted.remove(&t, &v)),
        }
        was && !set(self)
    }

    /// Whether a held vertex's strong or roster reaches `t`, whose record was not held when it
    /// was judged (`unknown`): `t` is wanted.
    pub(crate) fn awaits_record(&self, t: &Tid) -> bool {
        self.unknown.get(t).is_some_and(|v| !v.is_empty())
    }

    /// The things a held vertex awaits (`awaits_record`), read whole.
    pub(crate) fn unknown_keys(&self) -> Vec<Tid> {
        self.unknown.keys_held().copied().collect()
    }

    /// A cursor over the things a held vertex comes to await (`awaits_record`).
    pub(crate) fn unknown_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.unknown.feed()
    }

    /// Sets whether `v`'s strong to `t` counts for `awaits_record`.
    fn set_unknown(&mut self, t: Tid, v: Vx, on: bool) {
        if on {
            self.unknown.insert(t, (v, false));
        } else {
            self.unknown.remove(&t, &(v, false));
        }
    }

    /// Sets the holders on held vertex `v`'s thing's roster whose record is not held to `now`
    /// (`unknown`, `wanted_holders`).
    fn set_wanted_holders(&mut self, v: Vx, now: &BTreeSet<Tid>) {
        let was = self.wanted_holders.get(&v).cloned().unwrap_or_default();
        for h in was.difference(now) {
            self.wanted_holders.remove(&v, h);
            self.unknown.remove(h, &(v, true));
        }
        for h in now.difference(&was) {
            self.wanted_holders.insert(v, *h);
            self.unknown.insert(*h, (v, true));
        }
    }

    /// Tests and debugging (`Engine::why_kept`): the node closure's tree path to `t`, from the
    /// node root, by one vertex of it.
    #[cfg(debug_assertions)]
    pub(crate) fn path(&self, t: &Tid) -> Option<Vec<Vx>> {
        let ks = self.tree.held.get(t)?;
        let k = ks.iter().next()?;
        let mut path = vec![(*k, *t)];
        while let Some(p) = self.parent_of(path.last()?) {
            if path.contains(p) {
                break;
            }
            path.push(*p);
        }
        path.reverse();
        Some(path)
    }

    /// A cursor over the things coming to be held read from now on.
    pub(crate) fn read_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.read.feed()
    }

    /// Whether `t` is held read now (a read of that thing alone).
    pub(crate) fn reads_now(&self, t: &Tid) -> bool {
        self.read.contains(t)
    }

    /// Every thing the node holds, stubs included (a read of it whole).
    pub(crate) fn things(&self) -> impl Iterator<Item = &Tid> {
        self.tree.held.keys_held()
    }

    /// Whether the sync set's walk reaches `t` (spec/sync-set.md §4 Sourced away): the node
    /// closure through no thing sourced at another node.
    pub(crate) fn synced(&self, t: &Tid) -> bool {
        self.synced.held.contains_key(t)
    }

    /// Every thing the sync set's walk reaches (a read of it whole).
    pub(crate) fn synced_things(&self) -> impl Iterator<Item = &Tid> {
        self.synced.held.keys_held()
    }

    /// A cursor over the things entering the sync set's walk from now on.
    pub(crate) fn synced_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.synced.held.feed()
    }

    /// The things the sync set's walk takes no path through.
    pub(crate) fn away(&self) -> &JSet<Tid> {
        &self.away
    }

    /// The things that left and are not released yet, each with the class it left at (a stamped
    /// read, whole).
    pub(crate) fn left(&self) -> &std::collections::BTreeMap<Tid, Class> {
        &self.left
    }

    /// `t` released: it is no longer noted as left.
    pub(crate) fn released(&mut self, t: &Tid) {
        self.left.remove(t);
    }

    /// The reference index: a row of `source`'s strong to `target` appeared or went
    /// (`refs::note`).
    pub(crate) fn note_row(&mut self, source: Tid, target: Tid) {
        if self.tree.held.contains_key(&source) {
            self.rows.insert(target, source);
        }
    }

    /// The node root's follow of `t` (a link or locator being redeemed) moved: judged again as a
    /// strong of the root appearing or going.
    pub(crate) fn note_followed(&mut self, root: Option<Tid>, t: Tid) {
        if let Some(r) = root {
            self.note_row(r, t);
        }
    }

    /// The held vertices.
    fn vertices(&self) -> Vec<Vx> {
        self.tree.vx.iter().copied().collect()
    }

    fn is_held(&self, v: &Vx) -> bool {
        self.tree.is_held(v)
    }

    /// Sets reached `t`'s class as judged; whether it moved.
    fn set_class(&mut self, t: Tid, c: Class) -> bool {
        if c != Class::Stub {
            self.left.remove(&t);
        }
        // a class judged as it was writes nothing: every grant from its vertex reads it
        if self.class.get(&t) == Some(&c) {
            return false;
        }
        self.class.insert(t, c);
        match c {
            Class::Read => drop(self.read.insert(t)),
            _ => drop(self.read.remove(&t)),
        }
        true
    }

    /// Notes a grant from `v` to `w` linked or unlinked.
    fn moved_grant(&mut self, v: Vx, w: Vx) {
        self.moved.insert((v, w));
    }

    fn link(&mut self, v: Vx, w: Vx) {
        osis_base::costs::count("closure: grants examined", 1);
        self.out.insert(v, w);
        self.inn.insert(w, v);
        self.moved_grant(v, w);
    }

    fn unlink(&mut self, v: Vx, w: Vx) {
        osis_base::costs::count("closure: grants examined", 1);
        self.out.remove(&v, &w);
        self.inn.remove(&w, &v);
        self.moved_grant(v, w);
        for y in self.by.get(&(v, w)).cloned().unwrap_or_default() {
            self.by.remove(&(v, w), &y);
            self.gave.remove(&(v, y));
        }
    }

    /// Sets what `v`'s grant to `y` gives to `now`: each vertex given linked while some grant of
    /// `v` gives it (`by`). The vertices newly linked and those no grant of `v` gives any more.
    fn set_given(&mut self, v: Vx, y: Tid, now: BTreeSet<Vx>) -> (Vec<Vx>, Vec<Vx>) {
        let old = self.gave.get(&(v, y)).cloned().unwrap_or_default();
        let (mut linked, mut gone) = (Vec::new(), Vec::new());
        for w in now.difference(&old) {
            if !self.by.get(&(v, *w)).is_some_and(|s| !s.is_empty()) {
                self.link(v, *w);
                linked.push(*w);
            }
            self.by.insert((v, *w), y);
        }
        for w in old.difference(&now) {
            self.by.remove(&(v, *w), &y);
            if !self.by.get(&(v, *w)).is_some_and(|s| !s.is_empty()) {
                self.out.remove(&v, w);
                self.inn.remove(w, &v);
                self.moved_grant(v, *w);
                osis_base::costs::count("closure: grants examined", 1);
                gone.push(*w);
            }
        }
        match now.is_empty() {
            true => drop(self.gave.remove(&(v, y))),
            false => drop(self.gave.insert((v, y), now)),
        }
        (linked, gone)
    }

    /// `x` held, hanging from `p` (none: the root), with no out-list yet.
    fn hold(&mut self, x: Vx, p: Option<Vx>) {
        self.tree.hold(x, p);
        self.left.remove(&x.1);
    }

    /// `x` dropped from the tree (`Tree::detach`): its out-list and wanted holders go, and a
    /// reached thing's class; the class it was held at.
    fn dropped(&mut self, x: Vx) -> Class {
        for y in self.out.get(&x).cloned().unwrap_or_default() {
            self.unlink(x, y);
        }
        self.set_wanted_holders(x, &BTreeSet::new());
        match x.0 {
            Kind::Reach => {
                self.read.remove(&x.1);
                self.class.remove(&x.1).unwrap_or(Class::Stub)
            }
            Kind::Stub => Class::Stub,
        }
    }

    /// The node closure's tree grant on `w` went (`Tree::detach`); the vertices dropped, each
    /// with the class it was held at.
    fn detach(&mut self, rv: Vx, w: Vx) -> Vec<(Vx, Class)> {
        let g = Grants { out: &self.out, inn: &self.inn, away: None, root: rv };
        let rest = self.tree.detach(g, w);
        rest.into_iter().map(|x| (x, self.dropped(x))).collect()
    }

    /// Brings the sync set's tree up to the out-lists' grants that moved (`moved`), as the node
    /// closure's tree follows them: a removed tree grant detached, a grant added from a held
    /// vertex spread. Work in proportion to what moved and what it brings in or drops.
    fn settle_synced(&mut self, rv: Vx) -> Result<()> {
        let moved: Vec<(Vx, Vx)> = self.moved.iter().copied().collect();
        for e in &moved {
            self.moved.remove(e);
        }
        for (v, w) in &moved {
            if self.synced.parent.get(w) == Some(v) && !self.out.get(v).is_some_and(|o| o.contains(w)) {
                let g = Grants { out: &self.out, inn: &self.inn, away: Some(&self.away), root: rv };
                self.synced.detach(g, *w);
            }
        }
        if self.tree.is_held(&rv) && !self.synced.is_held(&rv) {
            self.synced.hold(rv, None);
        }
        let g = Grants { out: &self.out, inn: &self.inn, away: Some(&self.away), root: rv };
        let fresh: Vec<(Vx, Vx)> = moved.into_iter().filter(|(v, w)| self.synced.is_held(v) && !self.synced.is_held(w) && g.admits(w) && self.out.get(v).is_some_and(|o| o.contains(w))).map(|(v, w)| (w, v)).collect();
        spread(&mut GrowSynced(self, rv), fresh)
    }

    /// Sets the things the sync set's walk takes no path through (spec/sync-set.md §4 Sourced
    /// away), between transactions: each thing sourced away detaches its vertices from the sync set's tree
    /// (work in proportion to what is below it), each one back spreads from its held referrers.
    pub(crate) fn set_away(&mut self, root: Option<Tid>, away: BTreeSet<Tid>) -> Result<()> {
        let gone: Vec<Tid> = self.away.iter().filter(|t| !away.contains(*t)).copied().collect();
        let new: Vec<Tid> = away.iter().filter(|t| !self.away.contains(*t)).copied().collect();
        for t in &gone {
            self.away.remove(t);
        }
        self.away.extend(new.iter().copied());
        let Some(root) = root else { return Ok(()) };
        let rv = (Kind::Reach, root);
        for t in &new {
            for c in self.synced.held.get(t).cloned().unwrap_or_default() {
                let w = (c, *t);
                if w != rv && self.synced.is_held(&w) {
                    let g = Grants { out: &self.out, inn: &self.inn, away: Some(&self.away), root: rv };
                    self.synced.detach(g, w);
                }
            }
        }
        let mut fresh = Vec::new();
        for t in &gone {
            for c in self.tree.held.get(t).into_iter().flatten() {
                let w = (*c, *t);
                if let Some(r) = self.inn.get(&w).into_iter().flatten().find(|r| self.synced.is_held(r)) {
                    fresh.push((w, *r));
                }
            }
        }
        spread(&mut GrowSynced(self, rv), fresh)
    }
}

impl Core {
    /// Whether `t`'s keys open `x` (spec/sync-set.md §2 Readable closure): `t`'s effective role on
    /// `x` is read or above, through record grants and grants with key access (`reads_now`), or
    /// the public's is (`public_reads`). A thing reads as itself.
    pub(crate) fn keys_open(&self, t: &Tid, x: &Tid) -> bool {
        self.created(x).is_some() && (t == x || self.reads_now(t, x) || self.public_reads(x))
    }

    /// Whether the public reads `a` by its own grant there, as `a`'s role commits held
    /// here show it. Who writes it: `a`'s admins (a grant on `a`).
    pub(crate) fn public_reads(&self, a: &Tid) -> bool {
        self.roster_of(a).get(&Tid::PUBLIC).is_some_and(|e| e.role >= Role::Read)
    }

    /// `Engine::covering` of thing `x`: `x` where it is a sharing point, and each sharing point
    /// with an effective role on `x` now (`Timelines::roles_now`: through holders and record
    /// grants), the public aside. Who writes it: the admins of `x` and of each thing on the way.
    pub(crate) fn covering_now(&self, x: &Tid) -> std::collections::BTreeMap<Tid, Role> {
        let roles = self.roles_held_now(x);
        let mut out: std::collections::BTreeMap<Tid, Role> = roles.iter().filter(|(p, _)| **p != Tid::PUBLIC && self.sharing_point(p)).map(|(p, r)| (*p, *r)).collect();
        // one whose record is not held is opened as a sharing point (`Engine::is_sharing_point`)
        if self.created(x).is_none() || self.sharing_point(x) {
            out.insert(*x, Role::Admin);
        }
        out
    }

    /// Whether `x` is followed as a sharing point (spec/sync.md §1): one by the role parts held,
    /// or one this node cannot tell is none: its record not held (a link's K before its record
    /// arrives, spec/links.md §2 Redeem), or reached by a strong and held as a stub with no
    /// secret of `x`, so its role entries, which say whether a grant made it one, are unopened:
    /// a role given it later through a holder is found by that holder's claim at `x`'s head
    /// (spec/sync-set.md §2 Stubs). The last is followed for its credentials alone: what covers
    /// `x` stays what its role parts held say (`covering_now`). A stub followed only to judge
    /// roles (a record chain's, a roster's holder) is never read here, so no claim is tried
    /// there. Invariant (security): this only makes the node ask Head and try its own claims;
    /// a peer answers Head and accepts a claim only by its own rosters. Who writes it: `x`'s
    /// minting and admins, the strongs the walk reads and the secrets this node holds.
    pub(crate) fn opened_as_point(&self, x: &Tid) -> bool {
        self.created(x).is_none() || self.sharing_point(x) || (self.ix.closure.reached_stub(x) && self.epochs(x).is_none_or(|e| e.opening().is_empty()))
    }

    /// `Engine::stub_covering` of thing `x` (sync being the lowest role, "sync or above" is any
    /// role): the sharing points covering `x` (`covering_now`), and each sharing point on which
    /// `x` has an effective role now (`Timelines::roles_now`), among the things `x` reaches as a
    /// holder or mint admin that are no leaf (`Held::reach_branching`: a leaf is no sharing point
    /// and reaches nothing), so a node thing's search costs what its account shares, not what it
    /// holds; the sharing points covering a thing a grant on `x` held here ever gave a role (a
    /// removal saying retain, a grant in form, gives none; `x`'s mint admin, by its record grant,
    /// among them), whatever followed, so a peer behind on its lowering is served it; the public
    /// aside, as in `covering_now`; with `x`'s record not held, the sharing points a peer found
    /// it within. Who writes it: the admins of `x` and of each thing on the way (a grant on `x`
    /// counts only valid by the role parts held here), and for a found thing the peer that
    /// found it.
    pub(crate) fn stub_covering_now(&self, x: &Tid) -> std::collections::BTreeSet<Tid> {
        let mut out: std::collections::BTreeSet<Tid> = self.covering_now(x).into_keys().collect();
        let mut ever: std::collections::BTreeSet<Tid> = self.created(x).and_then(|r| r.mint_admin()).into_iter().collect();
        if let Some(on) = self.timelines().on(x) {
            ever.extend(on.applied().filter(|(_, o)| o.grant.as_ref().is_some_and(|g| !g.says_retain())).filter_map(|(_, o)| o.holder.thing()));
        }
        ever.remove(&Tid::PUBLIC);
        ever.remove(x);
        osis_base::costs::count("sync: stub covering holders ever judged", ever.len() as u64);
        for h in ever {
            out.extend(self.covering_now(&h).into_keys());
        }
        let reached = self.ix.held.reach_branching(&std::collections::BTreeSet::from([*x]));
        osis_base::costs::count("sync: stub covering things judged", reached.len() as u64);
        for p in reached {
            if p != *x && self.sharing_point(&p) && self.roles_held_now(&p).contains_key(x) {
                out.insert(p);
            }
        }
        // nothing held judges it yet: the peer's word that found it (spec/sync-opens.md §4 Wanted)
        if self.created(x).is_none() {
            out.extend(self.found.points(x));
        }
        out
    }

    /// The effective roles on `x` now (`Timelines::roles_now`), read on the memo clock up to the
    /// first `until` they depend on: a memo reading them moves when that passes, not at every
    /// tick.
    fn roles_held_now(&self, x: &Tid) -> std::sync::Arc<std::collections::BTreeMap<Tid, Role>> {
        self.time.at(|now| {
            let (roles, until) = self.timelines().roles_now(x, crate::flows::ts_at(now));
            (roles, until.map(|u| u.0))
        })
    }

    /// Whether `t` is a sharing point (spec/sync.md §1): minted with a key, or ever given a grant
    /// other than its record grant, by the role parts held here (an applied grant write naming
    /// a thing other than its mint admin, whatever followed). Once one, always one: a removal
    /// leaving `t` no outside holder is served within an open of `t`, as any. Who writes it:
    /// `t`'s minting (its record) and `t`'s admins (its grants).
    pub(crate) fn sharing_point(&self, t: &Tid) -> bool {
        let Some(r) = self.created(t) else { return false };
        if r.key().is_some() {
            return true;
        }
        let m = r.mint_admin();
        let Some(on) = self.timelines().on(t) else { return false };
        on.applied().any(|(_, o)| o.grant.is_some() && o.holder.thing().is_some_and(|h| Some(h) != m))
    }
}

/// How the node holds reached thing `x` (spec/sync-set.md §2 Node closure): read at its role read
/// or above with a read secret of `x` (boxed or derived); kept unread at sync with a sync secret
/// of it (one a box gave, `Core::unread`, among them); else a stub. The node root is read. The
/// role is the node's own things' and the public's over the grants that count
/// (`rotation::role_here`).
fn class_of(core: &Core, x: &Tid) -> Class {
    if core.node_root == Some(*x) {
        return Class::Read;
    }
    if let Some(a) = plain_admin(core, x) {
        let c = plain_class(core, x, &a);
        #[cfg(debug_assertions)]
        {
            let walked = osis_base::costs::paused(|| osis_base::memo::unrecorded(|| walked_class(core, x)));
            debug_assert_eq!(c, walked, "{x}: its class by its mint admin {a}'s row, and walked");
        }
        return c;
    }
    walked_class(core, x)
}

/// What the node holds of mint admin `a` (`Core::admin_holds`): its role there by `a`'s grants
/// as held (`rotation::held_role`; `a` one of the node's own things: admin, as a thing reads as
/// itself), and whether it holds a read and a sync secret of `a`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AdminHold {
    role: Option<Role>,
    read: bool,
    sync: bool,
}

fn admin_hold(core: &Core, a: &Tid) -> AdminHold {
    let role = if core.is_own(a) { Some(Role::Admin) } else { crate::rotation::held_role(core, a) };
    let e = core.epochs(a);
    let holds = |r: Role| e.as_ref().is_some_and(|e| e.role(r).holds_any());
    AdminHold { role, read: holds(Role::Read), sync: holds(Role::Sync) }
}

/// The mint admin of `x` when `x` has no grants of its own, so that the node's role on it is its
/// role on the mint admin capped by the record grant, and its secrets are the mint admin's
/// derived (spec/keys.md §3 Derived epochs): minted with no key, no sharing point
/// (`Core::sharing_point`), and no secrets or link key of its own. Reads `x`'s own
/// rows alone, none of the mint admin's.
pub(crate) fn plain_admin(core: &Core, x: &Tid) -> Option<Tid> {
    let r = core.created(x)?;
    let a = r.mint_admin().filter(|_| r.key().is_none())?;
    let own = core.ix.secrets.contains_key(x) || core.link_keys.contains_key(x);
    (!own && !core.sharing_point(x)).then_some(a)
}

/// `class_of` of `x` with no grants of its own, by its mint admin `a`'s row (`AdminHold`, kept up
/// to date by `judge_class`) and its record grant: a rotation of `a` moves no such thing's class.
fn plain_class(core: &Core, x: &Tid, a: &Tid) -> Class {
    let Some(h) = core.admin_holds.row_of(a) else { return walked_class(core, x) };
    let g = core.grant_holders(x).into_iter().filter(|(m, _)| m == a).map(|(_, r)| r).max();
    let role = h.role.min(g);
    if role >= Some(Role::Read) && h.read {
        Class::Read
    } else if role >= Some(Role::Sync) && h.sync {
        Class::Kept
    } else {
        Class::Stub
    }
}

/// `class_of` by the node's role on `x` and the secrets it holds of `x`, each found whole.
fn walked_class(core: &Core, x: &Tid) -> Class {
    let role = crate::rotation::role_here(core, x);
    let e = core.epochs(x);
    let holds = |r: Role| e.as_ref().is_some_and(|e| e.role(r).holds_any());
    if role >= Some(Role::Read) && holds(Role::Read) {
        Class::Read
    } else if role >= Some(Role::Sync) && (holds(Role::Sync) || core.unread(x).holds_any()) {
        Class::Kept
    } else {
        Class::Stub
    }
}

/// What `x` references, `x` aside, each with whether a strong does: its current values'
/// strongs and weaks (a fire's are history) and its held history's, held fires included
/// (`refs::kept`).
fn refs_from(tx: &mut Tx<'_>, x: &Tid) -> Result<std::collections::BTreeMap<Tid, bool>> {
    let mut out = std::collections::BTreeMap::new();
    for r in crate::engine::refs::from(tx, x)? {
        if crate::engine::refs::holds_target(r.kind, &r.ak) {
            out.insert(r.target, true);
        } else if crate::engine::refs::holds_stub(r.kind, &r.ak) {
            out.entry(r.target).or_insert(false);
        }
    }
    for (t, k, _) in crate::engine::refs::kept::from(tx, x)? {
        match k {
            RefKind::Strong => drop(out.insert(t, true)),
            RefKind::Weak => drop(out.entry(t).or_insert(false)),
        }
    }
    if tx.core.node_root == Some(*x) {
        out.extend(followed(tx.core).map(|t| (t, true)));
    }
    out.remove(x);
    Ok(out)
}

/// The things of share links being redeemed, each K and target (spec/sync-set.md §4): held as
/// strongs of the node root are, so each is in the node closure while followed, read once a read
/// secret of it is held, else a stub. A locator's thing is wanted, never held so: only the strong
/// its redeemer writes brings it in.
fn followed(core: &Core) -> impl Iterator<Item = Tid> + '_ {
    let fl = &core.followed_links;
    let ks = fl.all().iter().filter(|(_, l)| l.is_some()).map(|(k, _)| k);
    ks.chain(fl.targets().keys()).filter(|t| crate::per_unit::heads::followable(core, t)).copied()
}

/// Whether `t` is a thing of a share link being redeemed (`followed`).
fn link_held(core: &Core, t: &Tid) -> bool {
    let fl = &core.followed_links;
    (fl.target_of(t).is_some() || fl.get(t).is_some_and(|l| l.is_some())) && crate::per_unit::heads::followable(core, t)
}

/// Whether `x` references `y` now (`refs_from`): `Some(true)` by a strong, `Some(false)` by a
/// weak alone.
fn ref_to(tx: &mut Tx<'_>, x: &Tid, y: &Tid) -> Result<Option<bool>> {
    if x == y {
        return Ok(None);
    }
    if tx.core.node_root == Some(*x) && link_held(tx.core, y) {
        return Ok(Some(true));
    }
    written_ref_to(tx, x, y)
}

/// `ref_to` by `x`'s data alone, no follow of a link being redeemed counted.
fn written_ref_to(tx: &mut Tx<'_>, x: &Tid, y: &Tid) -> Result<Option<bool>> {
    let kept = |tx: &mut Tx<'_>, k| crate::engine::refs::kept::holds_from(tx, x, y, k);
    if crate::engine::refs::strong_from(tx, x, y)? || kept(tx, RefKind::Strong)? {
        return Ok(Some(true));
    }
    Ok((crate::engine::refs::weak_from(tx, x, y)? || kept(tx, RefKind::Weak)?).then_some(false))
}

/// Whether `x` holds a strong to `y` now, in a current value or its held history.
fn strong_to(tx: &mut Tx<'_>, x: &Tid, y: &Tid) -> Result<bool> {
    Ok(ref_to(tx, x, y)? == Some(true))
}

/// What the walk takes from vertex `v` by a reference of its thing to `y`, a strong where
/// `strong` (spec/sync-set.md §2):
/// - with `y` its own thing, from every vertex (held or followed): its mint admin's stub
///   (`chain_stub`) and its roster's holders whose record the node holds (`holder_stubs`);
/// - from a thing held read (the node root among them), a strong to a thing whose record the node
///   holds reaches it; a weak brings nothing.
fn given_by(core: &Core, v: Vx, y: Tid, strong: bool) -> BTreeSet<Vx> {
    let mut out = BTreeSet::new();
    let (k, x) = v;
    if y == x {
        if core.created(&x).is_some() && core.node_root != Some(x) {
            chain_stub(core, &x, &mut out);
            if gives_holders(core, &x) {
                holder_stubs(core, &x, &mut out);
            }
        }
        out.remove(&(Kind::Stub, x));
        return out;
    }
    let class = core.ix.closure.class.get(&x).copied().unwrap_or(Class::Stub);
    if k == Kind::Stub || (class != Class::Read && core.node_root != Some(x)) || !strong || core.created(&y).is_none() {
        return out;
    }
    out.insert((Kind::Reach, y));
    out
}

/// The stub of `y`'s mint admin, unless `y` is a sharing point or the admin the node root: each
/// stub followed gives its own, so the node follows `y`'s record chain up to and including its
/// first sharing point (spec/sync-set.md §2 Stubs: the things whose role parts decide `y`'s
/// derived secrets), and holds the role parts that judge its role on `y`. A vertex reads only
/// its own thing, so a grant on a mint admin moves none below it. Who writes it: `y`'s minting
/// (its record) and `y`'s admins (whether it is a sharing point).
fn chain_stub(core: &Core, y: &Tid, out: &mut BTreeSet<Vx>) {
    if core.sharing_point(y) {
        return;
    }
    if let Some(m) = core.mint_admin(y).filter(|m| core.node_root != Some(*m)) {
        out.insert((Kind::Stub, m));
    }
}

/// Brings the rows the node closure reads of mint admins up to date (`Core::admin_holds`),
/// before its followers are checked: a row that moved to the same value moves none of them.
fn refresh_admin_rows(core: &mut Core) {
    let Ok(_) = osis_base::memo::Cutoff::refresh_in(core, |c| &c.admin_holds, |c, a| Ok::<_, std::convert::Infallible>(admin_hold(c, a)));
}

/// Whether `x`'s grant to itself gives the holders on its roster (`holder_stubs`): unless `x` is
/// no sharing point and its mint admin is followed as a stub on its chain, which gives them (its
/// roster is the mint admin's, capped by the record grant). Following them per such thing would
/// make each a reader of its mint admin's roster.
fn gives_holders(core: &Core, x: &Tid) -> bool {
    core.sharing_point(x) || core.mint_admin(x).is_none_or(|m| core.node_root == Some(m))
}

/// The holders with a role on `x` whose record is held (spec/sync-set.md §2
/// Stubs), as stubs: so a role given the node through a holder later is learned. One whose record
/// is not held is wanted instead (`roster_holders`, `judge`). Who writes them: `x`'s admins (each
/// grant is its target's role part) and the holder's minting.
fn holder_stubs(core: &Core, x: &Tid, out: &mut BTreeSet<Vx>) {
    out.extend(roster_holders(core, x).into_iter().filter(|h| core.exists(h)).map(|h| (Kind::Stub, h)));
}

/// The holders with a role on `x` now, neither `x`, the node root nor the public.
fn roster_holders(core: &Core, x: &Tid) -> Vec<Tid> {
    let a = *x;
    let roles = core.time.at(|now| {
        let (r, until) = core.timelines().roles_now(&a, crate::flows::ts_at(now));
        (r, until.map(|u| u.0))
    });
    roles.keys().filter(|h| **h != a && **h != Tid::PUBLIC && core.node_root != Some(**h)).copied().collect()
}

/// Brings the node closure up to date with what moved since the last settle (module doc): at
/// each transaction's end, and after an open.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    // the strongs held history holds, as its bodies moved (`refs::kept`)
    crate::engine::refs::kept::settle(tx)?;
    let Some(root) = tx.core.node_root else { return Ok(()) };
    let rv = (Kind::Reach, root);
    loop {
        let mut f = std::mem::take(&mut tx.core.closure_follow);
        let r = settle_with(tx, &mut f, rv);
        tx.core.closure_follow = f;
        r?;
        // the grants of what the node newly holds count (`rotation::grants_count`), so a box its
        // roles had kept out opens, and the walk reads by the secret it gives: the two settle
        // together
        if !crate::flows::retake(tx)? {
            return Ok(());
        }
    }
}

fn settle_with(tx: &mut Tx<'_>, f: &mut Follow, rv: Vx) -> Result<()> {
    f.acted = true;
    f.gone.clear();
    if std::mem::take(&mut f.reset) {
        let was = std::mem::replace(&mut f.fx, Effects::new("closure: grants"));
        f.cls = Effects::new("closure: classes");
        f.before = f.known.then_some(was);
        let all = tx.core.ix.closure.vertices();
        osis_base::costs::count("closure: refollowed", all.len() as u64);
        for v in all {
            want(tx, f, v)?;
        }
    }
    if !tx.core.ix.closure.is_held(&rv) {
        tx.core.ix.closure.hold(rv, None);
        want(tx, f, rv)?;
    }
    loop {
        // the strongs that appeared, followed from each reached vertex of their source held as
        // they are taken: a vertex held since was walked whole by the growth holding it
        let cl = &tx.core.ix.closure;
        let rows: Vec<(Tid, Tid)> = cl.rows.iter().flat_map(|(y, xs)| xs.iter().map(|x| (*x, *y))).collect();
        for (x, y) in &rows {
            tx.core.ix.closure.rows.remove(y, x);
            let v = (Kind::Reach, *x);
            if tx.core.ix.closure.is_held(&v) {
                let now = judge(tx, f, v, *y)?;
                apply(tx, f, rv, v, *y, now)?;
            }
        }
        // the classes that may have moved: a moved class makes its vertex's grants due (they
        // read it); the mint admins' rows first, so one that moved to the same value moves none
        refresh_admin_rows(tx.core);
        let classes = f.cls.due();
        for t in &classes {
            judge_class(tx, f, *t);
        }
        let due = f.fx.due();
        if due.is_empty() && classes.is_empty() && tx.core.ix.closure.rows.is_empty() {
            // each thing out of the node closure now, noted with the class it was dropped at
            let cl = &mut tx.core.ix.closure;
            for (t, c) in std::mem::take(&mut f.gone) {
                if !cl.holds(&t) && c != Class::Stub {
                    let was = cl.left.get(&t).copied();
                    // read before kept: the units it was read in wait too
                    let c = match was {
                        Some(Class::Read) => Class::Read,
                        _ => c,
                    };
                    cl.left.insert(t, c);
                }
            }
            f.before = None;
            f.known = true;
            return cl.settle_synced(rv);
        }
        for (v, y) in due {
            if !tx.core.ix.closure.is_held(&v) {
                f.fx.unwant(&(v, y));
                continue;
            }
            let now = judge(tx, f, v, y)?;
            apply(tx, f, rv, v, y, now)?;
        }
    }
}

/// Judges reached thing `t`'s class (`class_of`), followed while its vertex is held.
fn judge_class(tx: &mut Tx<'_>, f: &mut Follow, t: Tid) {
    if !tx.core.ix.closure.is_held(&(Kind::Reach, t)) {
        f.cls.unwant(&t);
        return;
    }
    // a thing with no grants of its own judges by its mint admin's row, brought up to date first
    if let Some(a) = plain_admin(tx.core, &t) {
        let Ok(_) = osis_base::memo::Cutoff::get_in(tx.core, |c| &c.admin_holds, &a, |c, a| Ok::<_, std::convert::Infallible>(admin_hold(c, a)));
    }
    let core = &*tx.core;
    let c = match f.cls.settle(&t, || class_of(core, &t)) {
        Some((_, c)) => c,
        None => f.cls.current(&t).unwrap_or(Class::Stub),
    };
    let was = tx.core.ix.closure.class.get(&t).copied();
    tx.core.ix.closure.set_class(t, c);
    // held as a stub alone from now on: it left the node closure (lowering read to kept unread is
    // no leaving)
    if let Some(w @ (Class::Read | Class::Kept)) = was
        && c == Class::Stub
    {
        let e = f.gone.entry(t).or_insert(w);
        *e = (*e).min(w);
    }
}

/// Follows every grant of held vertex `v`, and a reached one's class: O(its thing's references).
fn want(tx: &mut Tx<'_>, f: &mut Follow, v: Vx) -> Result<()> {
    f.fx.want((v, v.1));
    if v.0 == Kind::Stub {
        return Ok(());
    }
    f.cls.want(v.1);
    for y in refs_from(tx, &v.1)?.into_keys() {
        f.fx.want((v, y));
    }
    Ok(())
}

/// What `v`'s grant to `y` gives: nothing without a reference (the grant followed no more), else
/// what `given_by` says, recorded as what the grant follows. `y` the vertex's own thing: the
/// holders it is read through.
fn judge(tx: &mut Tx<'_>, f: &mut Follow, v: Vx, y: Tid) -> Result<BTreeSet<Vx>> {
    let strong = if y == v.1 {
        false
    } else {
        let r = if v.0 == Kind::Stub { None } else { ref_to(tx, &v.1, &y)? };
        let Some(strong) = r else {
            f.fx.unwant(&(v, y));
            set_targeted(tx, y, v, false);
            tx.core.ix.closure.set_unknown(y, v, false);
            return Ok(BTreeSet::new());
        };
        // only a thing held read reaches by its strongs
        let reads = tx.core.ix.closure.class.get(&v.1) == Some(&Class::Read) || tx.core.node_root == Some(v.1);
        let strong = strong && reads;
        set_targeted(tx, y, v, strong);
        // a strong to a thing whose record is not held awaits it: a record blob's copy of it,
        // kept loose, is learned (spec/commits.md §4 Records)
        let unknown = strong && !tx.core.exists(&y);
        tx.core.ix.closure.set_unknown(y, v, unknown);
        if unknown {
            tx.core.waits.loose.want(&y);
        }
        strong
    };
    let new = y != v.1 && f.known && !f.before.as_ref().unwrap_or(&f.fx).wants(&(v, y));
    f.fx.want((v, y));
    if new {
        let held = f.gone.contains_key(&y);
        refetch(tx, y, held)?;
    }
    let core = &*tx.core;
    let got = match f.fx.settle(&(v, y), || given_by(core, v, y, strong)) {
        Some((_, now)) => now,
        None => f.fx.current(&(v, y)).unwrap_or_default(),
    };
    // its roster's holders whose record is not held are wanted, as a strong's target is (the
    // grant's settle read their records, so it is due again once one arrives)
    if y == v.1 {
        let wanted: BTreeSet<Tid> = match tx.core.created(&y).is_some() && tx.core.node_root != Some(y) && gives_holders(tx.core, &y) {
            true => roster_holders(&*tx.core, &y).into_iter().filter(|h| !tx.core.exists(h)).collect(),
            false => BTreeSet::new(),
        };
        for h in &wanted {
            tx.core.waits.loose.want(h);
        }
        tx.core.ix.closure.set_wanted_holders(v, &wanted);
    }
    Ok(got)
}

/// A new grant to `y`, which the node held as certificates alone or not at all when
/// the transaction began (`retention::needed::Holding`: not in the node closure, nor leaving it,
/// nor dropped from it in this transaction, `was_held`), unless the pass in flight brought a
/// minting of `y` while the node held none and nothing of `y` was forgotten since
/// (`Core::brought`): `y`'s units are pulled anew from every source, so what was forgotten of `y` (its content outside the node closure, a body judged outside the
/// required set before the strong arrived) is fetched again (spec/sync-judgement.md §4 Dropped
/// bodies). Once per new grant, durable before the transaction adding it commits.
fn refetch(tx: &mut Tx<'_>, y: Tid, was_held: bool) -> Result<()> {
    let cl = &tx.core.ix.closure;
    if was_held || cl.holds(&y) || cl.left().contains_key(&y) || tx.core.brought.contains(&y) {
        return Ok(());
    }
    // a held commit minting `y` whose part on it was never taken: nothing keeps its blobs out
    let minting: Vec<osis_base::BlobId> = tx.core.mintings(&y).flat_map(|(c, _)| tx.core.ix.commit_blobs.get(&c).into_iter().flatten().copied().collect::<Vec<_>>()).collect();
    for b in minting {
        tx.blobs.unreceived(&b);
    }
    // every part on `y` is a body under its own thing unit: the referrer's units carry nothing of
    // it to fetch again
    if tx.core.created(&y).is_some() {
        crate::flows::pull_anew(tx, &y)?;
    }
    Ok(())
}

/// Notes whether `v`'s strong to `y` counts for `Closure::targeted`; `y` losing its last is
/// judged for what it still needs (`retention::needed`).
fn set_targeted(tx: &mut Tx<'_>, y: Tid, v: Vx, on: bool) {
    if tx.core.ix.closure.set_targeted(y, v, on) {
        tx.core.note_lost(y);
    }
}

/// Sets what held vertex `v`'s grant to `y` gives to `now`, moving the tree.
fn apply(tx: &mut Tx<'_>, f: &mut Follow, rv: Vx, v: Vx, y: Tid, now: BTreeSet<Vx>) -> Result<()> {
    let cl = &mut tx.core.ix.closure;
    let (linked, gone) = cl.set_given(v, y, now);
    let fresh: Vec<(Vx, Vx)> = linked.into_iter().filter(|w| !cl.is_held(w)).map(|w| (w, v)).collect();
    for w in gone {
        if tx.core.ix.closure.tree.parent.get(&w) == Some(&v) {
            for (x, c) in tx.core.ix.closure.detach(rv, w) {
                let e = f.gone.entry(x.1).or_insert(c);
                if c < *e {
                    *e = c;
                }
                // its grants and class are followed no more
                if x.0 == Kind::Reach {
                    f.cls.unwant(&x.1);
                    f.fx.unwant(&(x, x.1));
                    for y in refs_from(tx, &x.1)?.into_keys() {
                        f.fx.unwant(&(x, y));
                        set_targeted(tx, y, x, false);
                        tx.core.ix.closure.set_unknown(y, x, false);
                    }
                }
            }
        }
    }
    spread(&mut GrowClosure(tx, f), fresh)
}

/// The node closure's tree grown by judging each held vertex's class and grants.
struct GrowClosure<'t, 'a>(&'t mut Tx<'a>, &'t mut Follow);

impl Grow for GrowClosure<'_, '_> {
    fn grown(&self) -> &Tree {
        &self.0.core.ix.closure.tree
    }
    fn hold(&mut self, x: Vx, p: Vx) {
        self.0.core.ix.closure.hold(x, Some(p));
    }
    fn out(&mut self, x: Vx) -> Result<Vec<Vx>> {
        let mut out = Vec::new();
        // a stub gives its own record chain's and roster's stubs alone (`given_by`)
        let ys: Vec<Tid> = match x.0 {
            Kind::Stub => vec![x.1],
            Kind::Reach => {
                self.1.cls.want(x.1);
                judge_class(self.0, self.1, x.1);
                std::iter::once(x.1).chain(refs_from(self.0, &x.1)?.into_keys()).collect()
            }
        };
        for y in ys {
            let now = judge(self.0, self.1, x, y)?;
            out.extend(self.0.core.ix.closure.set_given(x, y, now).0);
        }
        Ok(out)
    }
}

/// Adds the target of every strong at any depth of `v` to `out` (the reference index's reading,
/// spec/data-model.md §8 What counts).
pub fn strongs_in(v: &osis_base::Value, out: &mut BTreeSet<Tid>) {
    crate::engine::refs::references(v, &mut |k, t, _| {
        if k == osis_base::RefKind::Strong {
            out.insert(t);
        }
    });
}

/// Debug: the node closure as followed equals one walked afresh from the node root by
/// `class_of` and `given_by` over every reference, and so does the sync set's tree, walked so
/// with every grant on a thing sourced away leading nowhere; each tree hangs every held vertex
/// from a held referrer (`Engine::check_index`, `Engine::check_closure`).
pub(crate) fn check_whole(tx: &mut Tx<'_>) -> Result<()> {
    let Some(root) = tx.core.node_root else { return Ok(()) };
    let rv = (Kind::Reach, root);
    let away: BTreeSet<Tid> = tx.core.ix.closure.away.iter().copied().collect();
    for v in tx.core.ix.closure.vertices().into_iter().filter(|v| v.0 == Kind::Reach) {
        let c = class_of(tx.core, &v.1);
        assert_eq!(tx.core.ix.closure.class.get(&v.1), Some(&c), "the class of {} differs from one judged afresh", v.1);
    }
    for (name, away) in [("the node closure", None), ("the sync set's walk", Some(&away))] {
        let mut seen = BTreeSet::from([rv]);
        let mut stack = vec![rv];
        while let Some(v) = stack.pop() {
            let mut refs: Vec<(Tid, bool)> = vec![(v.1, false)];
            if v.0 == Kind::Reach {
                refs.extend(refs_from(tx, &v.1)?);
            }
            for (y, strong) in refs {
                for w in given_by(tx.core, v, y, strong) {
                    if away.is_none_or(|c| !c.contains(&w.1)) && seen.insert(w) {
                        stack.push(w);
                    }
                }
            }
        }
        let cl = &tx.core.ix.closure;
        let tree = if away.is_some() { &cl.synced } else { &cl.tree };
        let held: BTreeSet<Vx> = tree.vx.iter().copied().collect();
        assert_eq!(held, seen, "{name} differs from one walked afresh");
        for v in &held {
            if *v != rv {
                let p = tree.parent.get(v);
                assert!(p.is_some_and(|p| tree.is_held(p) && cl.out.get(p).is_some_and(|o| o.contains(v))), "{name}: {v:?} hangs from {p:?}, which does not reach it");
            }
        }
    }
    Ok(())
}

/// Whether the node closure holds `t` by a strong written in a thing it holds read, not only by
/// the follow of a link being redeemed (spec/links.md §2 Redeeming: a join writes strongs to what only
/// the link holds).
pub(crate) fn held_by_strong(tx: &mut Tx<'_>, t: &Tid) -> Result<bool> {
    if !tx.core.ix.closure.holds(t) {
        return Ok(false);
    }
    let vs: Vec<Vx> = tx.core.ix.closure.targeted.get(t).into_iter().flatten().copied().collect();
    for v in vs {
        if written_ref_to(tx, &v.1, t)? == Some(true) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A thing a transaction's own commits made or wrote, as it must be held at its end.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Written {
    /// In the node closure.
    Held(Tid),
    /// Made with its role parts alone: in the node closure, or a holder with a role now on a
    /// thing in it, held as any holder of what the node syncs (its record and public key record
    /// go under that thing's unit, spec/sync-judgement.md §2 Public key record).
    Holder(Tid),
}

/// The things this transaction's own commits made or wrote, each held at its end as `Written`
/// says, or the transaction is refused (spec/sync-set.md §2 Writing, Minting a thing: a node writes
/// only what it holds; it fires at what it does not). A node with no node root yet (its first
/// start) checks nothing, nor a hostile writer (`skip_writer_rules`): a writer's rule.
pub(crate) fn check_written(tx: &mut Tx<'_>) -> Result<()> {
    if tx.core.node_root.is_none() || tx.core.skip_writer_rules {
        tx.core.wrote_on.clear();
        return Ok(());
    }
    let written = std::mem::take(&mut tx.core.wrote_on);
    let core = &*tx.core;
    let holder = |t: &Tid| core.ix.held.named_on(t).any(|y| core.ix.closure.holds(y) && core.keyed_role_now(t, y).is_some());
    for w in written {
        let (t, held) = match w {
            Written::Held(t) => (t, core.ix.closure.holds(&t)),
            Written::Holder(t) => (t, core.ix.closure.holds(&t) || holder(&t)),
        };
        if core.created(&t).is_some() && !held {
            return Err(crate::error::Error::NotHeld(t));
        }
    }
    Ok(())
}

/// The readable closure of `t` (spec/sync-set.md §2): `t`, and each thing reached from it by
/// strongs through things `t`'s keys open, that they open. The scope of `t`'s kept unit.
fn readable(tx: &mut Tx<'_>, t: &Tid) -> Result<BTreeSet<Tid>> {
    let mut seen = BTreeSet::from([*t]);
    let mut todo = vec![*t];
    while let Some(x) = todo.pop() {
        for (y, strong) in refs_from(tx, &x)? {
            if strong && !seen.contains(&y) && tx.core.keys_open(t, &y) {
                seen.insert(y);
                todo.push(y);
            }
        }
    }
    osis_base::costs::count("closure: readable walked", seen.len() as u64);
    Ok(seen)
}

impl Engine {
    /// The scope of `t`'s kept unit (spec/sync-set.md §2): its readable closure as held here. A
    /// memo per thing.
    pub fn sync_unit(&mut self, t: &Tid) -> Result<Arc<BTreeSet<Tid>>> {
        osis_base::memo::Memo::get_in(self, |e| &e.core.unit_of, t, |e| e.read(|tx| readable(tx, t)).map(Arc::new))
    }

    /// The scope of unit `u` (spec/sync.md §1): its thing for a thing unit, its thing's readable
    /// closure for a kept unit.
    pub fn scope(&mut self, u: &crate::sync::Unit) -> Result<Arc<BTreeSet<Tid>>> {
        match u.kind {
            crate::sync::UnitKind::Thing => Ok(Arc::new(BTreeSet::from([u.tid]))),
            crate::sync::UnitKind::Kept => self.sync_unit(&u.tid),
        }
    }

    /// Whether unit `u`'s scope is known whole here: no thing in it holds a part that may hold a
    /// strong as a header only (spec/sync-judgement.md §3).
    pub fn unit_settled(&mut self, u: &crate::sync::Unit) -> Result<bool> {
        let unit = self.scope(u)?;
        Ok(!unit.iter().any(|x| self.core.ix.missing_things.contains_key(x)))
    }

    /// The targets of `x`'s strongs the node does not hold (spec/sync-set.md §2 Not held): none
    /// when the node closure does not hold `x`. O(`x`'s strongs).
    pub fn not_held_from(&mut self, x: &Tid) -> Result<Vec<Tid>> {
        if !self.core.ix.closure.holds(x) {
            return Ok(Vec::new());
        }
        let x = *x;
        let ys: Vec<Tid> = self.run(|tx| refs_from(tx, &x))?.into_iter().filter(|r| r.1).map(|r| r.0).collect();
        Ok(ys.into_iter().filter(|y| !self.core.ix.closure.holds(y)).collect())
    }

    /// Those of `ys` that `x` strongly references and `not_held_from` would name: O(`ys`).
    pub fn not_held_among(&mut self, x: &Tid, ys: &BTreeSet<Tid>) -> Result<Vec<Tid>> {
        if !self.core.ix.closure.holds(x) {
            return Ok(Vec::new());
        }
        let x = *x;
        let ys: Vec<Tid> = ys.iter().filter(|y| !self.core.ix.closure.holds(y)).copied().collect();
        self.run(|tx| {
            let mut out = Vec::new();
            for y in ys {
                if strong_to(tx, &x, &y)? {
                    out.push(y);
                }
            }
            Ok(out)
        })
    }

    /// Every strong of the node closure `not_held_from` names, (thing, target): O(the node
    /// closure's strongs).
    pub fn not_held(&mut self) -> Result<Vec<(Tid, Tid)>> {
        let things: Vec<Tid> = self.core.ix.closure.things().copied().collect();
        let mut out = Vec::new();
        for t in things {
            out.extend(self.not_held_from(&t)?.into_iter().map(|y| (t, y)));
        }
        Ok(out)
    }

    /// Tests: panics unless the node closure as followed equals one walked afresh.
    #[doc(hidden)]
    pub fn check_closure(&mut self) {
        let r = self.checked_closure();
        assert!(r.is_ok(), "node closure walked afresh: {:?}", r.err());
    }

    /// `check_closure`, a failing read returned.
    pub(crate) fn checked_closure(&mut self) -> crate::Result<()> {
        osis_base::costs::paused(|| osis_base::memo::unrecorded(|| self.read(check_whole)))
    }

    /// The things the node closure reaches `t` through, `t` first, up to the node root
    /// (spec/sync-set.md §4: a thing on it sourced at another node takes `t` there).
    pub fn closure_path(&self, t: &Tid) -> Vec<Tid> {
        self.core.ix.closure.path_of(t)
    }

    /// Whether the node closure holds `t` (spec/sync-set.md §2).
    pub fn closure_holds(&self, t: &Tid) -> bool {
        self.core.ix.closure.holds(t)
    }

    /// Whether the node closure holds `t` by a written strong, not only by the follow of a link
    /// or locator being redeemed (`held_by_strong`): what redeeming it waits for.
    pub fn holds_by_strong(&mut self, t: &Tid) -> bool {
        let t = *t;
        self.read(|tx| held_by_strong(tx, &t)).unwrap_or(false)
    }

    /// Whether the node reads `t` (spec/sync-set.md §2), not kept unread.
    pub fn closure_reads(&self, t: &Tid) -> bool {
        self.core.ix.closure.reads(t)
    }

    /// Whether `t` is kept unread: in the node closure by a sync secret alone (spec/sync-set.md
    /// §2).
    pub(crate) fn kept_unread(&self, t: &Tid) -> bool {
        self.core.ix.closure.kept(t)
    }
}
