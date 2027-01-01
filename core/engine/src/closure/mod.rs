//! The node closure (spec/sync-set.md §2): what the walk from the node root by strongs reaches, each
//! thing held as the node's role there gives it, read or kept in a blind store.
//!
//! `Closure` is a spanning tree over the things reached, rooted at the node root. The walk goes on
//! from a thing held read alone, to each target of its strongs. A target's class (`class_of`) is the
//! node's role there; one whose grants are not held, or that give no role, is reached and not held: it
//! is wanted (spec/sync-opens.md §4), and nothing is reached through it.
//!
//! Work follows change (spec/sync-set.md §2 Cost): each reached thing's class is followed by an
//! `Effects` key, due when what it read moved; a strong appearing or going is told by the reference
//! index (`note_row`). A settle at each transaction's end applies both to the tree. A strong added
//! costs what it brings in. One removed that is not the tree's costs O(1); the tree's runs two
//! searches in step, stopping at the first answer: the target's other referrers walked up their tree
//! paths (one outside the target's subtree re-attaches it), and the target's subtree, which once
//! whole re-attaches each member a referrer outside it still reaches, and drops the rest. So a
//! removal costs at most twice the smaller search, never the target's fan-in from outside.

pub(crate) mod units;

use crate::engine::maps::{Indexed, JMap, JSet, JSetMap};
use crate::engine::{Engine, Tx};
use crate::error::Result;
use osis_base::memo::{Effects, Memo};
use osis_base::{ActorId, Tid, RefKind, Role};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

crate::engine::declare::derived! {
/// What follows the node closure: the sync set and its rows.
pub(crate) struct Kept {
    /// `Engine::sync_unit` per thing.
    unit_of: Memo<Tid, Arc<BTreeSet<Tid>>> = "sync: unit of",
    /// The sync set per unit (`units`), followed per thing.
    sync_rows: units::SyncRows,
    /// What the kept units read here cover.
    over: units::Over,
    /// The follower of the node closure's out-lists (`settle`).
    closure_follow: Follow,
    /// The (context, thing) members entering the node closure since the pend table's acts last
    /// ran (`take_entered`): while one did, the flows run again (`entering`).
    entered: Option<osis_base::memo::Feed<Tid>>,
}
}

impl Kept {
    pub(crate) fn committed(&mut self) {
        self.closure_follow.committed();
    }
    pub(crate) fn rolled_back(&mut self) {
        self.closure_follow.rolled_back();
    }
}

/// Notes what entered the node closure as seen (`entering`): the pend table judges what it
/// moved.
pub(crate) fn take_entered(tx: &mut Tx<'_>) {
    match tx.core.closure.entered.as_mut() {
        Some(f) => drop(f.added()),
        None => tx.core.closure.entered = Some(tx.core.ix.closure.read_feed()),
    }
}

/// Whether a member entered the node closure since `take_entered` last looked (its feed, read
/// without moving it) and is a member still: one a failed step's rollback took out again is not,
/// so a write that fails and stays due brings no other round. O(what was logged since).
pub(crate) fn entering(tx: &Tx<'_>) -> bool {
    let cl = &tx.core.ix.closure;
    tx.core.closure.entered.as_ref().is_some_and(|f| f.clone().added().iter().any(|t| cl.reads_now(t)))
}

/// How the node holds a thing (spec/sync-set.md §2 Node closure).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    /// At read or above: the walk goes on from its strongs.
    Read,
    /// At sync, or while it is pending on a fork: its kept unit; the walk stops.
    Kept,
}

/// The node closure (module doc). An index: a failed transaction's changes go back with it;
/// derived, so an open builds it again.
#[derive(Clone, Debug, Default)]
pub struct Closure {
    /// The things reached.
    reached: JSet<Tid>,
    /// Each reached thing but the node root: the referrer it hangs from in the tree.
    parent: JMap<Tid, Tid>,
    children: JSetMap<Tid, Tid>,
    /// Each thing held read: the targets of its strongs.
    out: JSetMap<Tid, Tid>,
    /// `out` the other way.
    inn: JSetMap<Tid, Tid>,
    /// Each thing held: how.
    class: JMap<Tid, Class>,
    /// The things held read.
    read: JSet<Tid>,
    /// The things that left the node closure and are not released yet, each as it was held.
    left: JMap<Tid, Class>,
    /// Strongs that appeared or went since the last settle, (source, target).
    rows: JSet<(Tid, Tid)>,
}

impl Indexed for Closure {
    fn commit(&mut self) {
        self.reached.commit();
        self.parent.commit();
        self.children.commit();
        self.out.commit();
        self.inn.commit();
        self.class.commit();
        self.read.commit();
        self.left.commit();
        self.rows.commit();
    }
    fn writes(&self) -> u64 {
        self.reached.writes() + self.parent.writes() + self.children.writes() + self.out.writes() + self.inn.writes() + self.class.writes() + self.read.writes() + self.left.writes() + self.rows.writes()
    }
    fn name(&mut self, _name: &'static str) {
        self.reached.name("index: closure reached");
        self.class.name("index: closure class");
        self.read.name("index: closure read");
        self.left.name("index: closure left");
        self.inn.name("index: closure strongs to");
    }
}

/// What follows each reached thing's class, outside the indexes: a rollback moves the stamps of what
/// it restores, and `reset` follows every reached thing afresh.
#[derive(Clone)]
pub(crate) struct Follow {
    class: Effects<Tid, Option<Class>>,
    reset: bool,
    /// A settle ran in the open transaction: a rollback of it undoes what the follower acted on.
    acted: bool,
    /// A settle has ended since the open: before it every strong is an old one (`refetch`).
    open: bool,
    /// What the running settle dropped, each as it was held when the settle began.
    gone: BTreeMap<Tid, Class>,
}

impl Default for Follow {
    fn default() -> Follow {
        Follow { class: Effects::new("closure: classes"), reset: true, acted: false, open: false, gone: BTreeMap::new() }
    }
}

impl Follow {
    fn rolled_back(&mut self) {
        self.reset |= std::mem::take(&mut self.acted);
    }
    fn committed(&mut self) {
        self.acted = false;
    }
}

impl Closure {
    /// How the node holds `t` now.
    pub(crate) fn class(&self, t: &Tid) -> Option<Class> {
        self.class.get(t).copied()
    }
    /// Whether the node closure holds `t`: read or kept in a blind store.
    pub(crate) fn holds(&self, t: &Tid) -> bool {
        self.class.contains_key(t)
    }
    /// Whether `t` is held read now.
    pub(crate) fn reads_now(&self, t: &Tid) -> bool {
        self.read.contains(t)
    }
    /// Whether `t` is kept in a blind store now.
    pub(crate) fn kept(&self, t: &Tid) -> bool {
        self.class(t) == Some(Class::Kept)
    }
    /// Whether a strong of a thing held read names `t`, held or not.
    pub(crate) fn reaches(&self, t: &Tid) -> bool {
        self.reached.contains(t)
    }
    /// Whether `t` is wanted: reached and not held.
    pub(crate) fn wants(&self, t: &Tid) -> bool {
        self.reaches(t) && !self.holds(t)
    }
    /// The things reached and not held, read whole.
    pub(crate) fn wanted(&self) -> Vec<Tid> {
        self.reached.iter().filter(|t| !self.holds(t)).copied().collect()
    }
    /// The things held read that name `t` by a strong.
    pub(crate) fn named_by(&self, t: &Tid) -> impl Iterator<Item = &Tid> {
        self.inn.get(t).into_iter().flatten()
    }
    /// A cursor over the things reached from now on.
    pub(crate) fn reached_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.reached.feed()
    }
    /// Every thing held (a read of it whole).
    pub(crate) fn things(&self) -> impl Iterator<Item = &Tid> {
        self.class.keys()
    }
    /// A cursor over the things coming to be held from now on.
    pub(crate) fn things_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.class.feed()
    }
    /// The things held read.
    pub(crate) fn read_set(&self) -> &JSet<Tid> {
        &self.read
    }
    /// A cursor over the things coming to be held read from now on.
    pub(crate) fn read_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.read.feed()
    }
    /// The things that left and are not released yet, each as it was held (a read of it whole).
    pub(crate) fn left(&self) -> &imbl::OrdMap<Tid, Class> {
        osis_base::costs::count("closure: things left listed", self.left.len() as u64);
        &self.left
    }
    /// A cursor over the things leaving from now on.
    pub(crate) fn left_feed(&self) -> osis_base::memo::Feed<Tid> {
        self.left.feed()
    }
    /// How `t` was held when it left the node closure, while not released.
    pub(crate) fn left_at(&self, t: &Tid) -> Option<Class> {
        self.left.get(t).copied()
    }
    /// `t`, held as `c` before, left. Invariant: nothing held is noted as left. Such a one is never released
    /// (`Engine::released`), so sync would ask for a pass of it again at the end of each, without end.
    fn leaves(&mut self, t: Tid, c: Class) {
        if !self.holds(&t) {
            self.left.insert(t, c);
        }
    }
    /// `t` released: it is no longer noted as left.
    pub(crate) fn released(&mut self, t: &Tid) {
        self.left.remove(t);
    }
    /// The reference index: a strong of `source` to `target` appeared or went.
    pub(crate) fn note_row(&mut self, source: Tid, target: Tid) {
        if self.read.contains(&source) {
            self.rows.insert((source, target));
        }
    }

    /// Tests and debugging (`Engine::why_kept`): the tree's path to `t`, from the node root.
    #[cfg(debug_assertions)]
    pub(crate) fn path(&self, t: &Tid) -> Option<Vec<Tid>> {
        let mut path = vec![*self.reached.get(t)?];
        while let Some(p) = self.parent.get(path.last()?).filter(|p| !path.contains(p)) {
            path.push(*p);
        }
        path.reverse();
        Some(path)
    }

    // ---- the tree ----

    fn hang(&mut self, x: Tid, p: Tid) {
        if let Some(old) = self.parent.insert(x, p) {
            self.children.remove(&old, &x);
        }
        self.children.insert(p, x);
    }

    fn unhang(&mut self, x: &Tid) {
        if let Some(p) = self.parent.remove(x) {
            self.children.remove(&p, x);
        }
    }

    fn set_class(&mut self, t: Tid, c: Option<Class>) {
        match c {
            Some(c) => drop(self.class.insert(t, c)),
            None => drop(self.class.remove(&t)),
        }
        match c {
            Some(Class::Read) => drop(self.read.insert(t)),
            _ => drop(self.read.remove(&t)),
        }
        if c.is_some() {
            self.left.remove(&t);
        }
    }

    /// `w`'s tree strong went (module doc): the two searches in step; then `w` hangs from another
    /// referrer, or its subtree is re-attached where referrers outside it reach. The rest are
    /// reached no more.
    fn detach(&mut self, root: Tid, w: Tid) -> BTreeSet<Tid> {
        self.unhang(&w);
        // search A: each other referrer's tree path, up to the root (outside) or to `w` (below)
        let mut last_ref: Option<Tid> = None;
        let mut at: Option<(Tid, Tid)> = None;
        let mut a_live = true;
        // search B: `w`'s subtree
        let (mut sub, mut seen) = (vec![w], BTreeSet::from([w]));
        let mut pending: VecDeque<Tid> = VecDeque::new();
        let mut expanding = 0;
        loop {
            if a_live {
                osis_base::costs::count("closure: removal steps", 1);
                match at {
                    None => {
                        // the next referrer, read one at a time: never a copy of `w`'s fan-in
                        let next = self.inn.get(&w).and_then(|s| match last_ref {
                            None => s.iter().next().copied(),
                            Some(l) => s.range((std::ops::Bound::Excluded(l), std::ops::Bound::Unbounded)).next().copied(),
                        });
                        at = next.map(|r| (r, r));
                        (last_ref, a_live) = (next.or(last_ref), next.is_some());
                    }
                    Some((_, c)) if c == w => at = None,
                    Some((r, c)) if c == root => {
                        // `r` is outside `w`'s subtree: `w` hangs from it, its subtree as it was
                        self.hang(w, r);
                        return BTreeSet::new();
                    }
                    Some((r, c)) => at = self.parent.get(&c).map(|p| (r, *p)),
                }
            }
            osis_base::costs::count("closure: removal steps", 1);
            match pending.pop_front() {
                Some(c) => {
                    if seen.insert(c) {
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
        // the subtree whole: re-attach what a referrer outside it still reaches
        let mut rest = seen.clone();
        let mut q: VecDeque<(Tid, Tid)> = VecDeque::new();
        for x in &sub {
            if let Some(r) = self.inn.get(x).into_iter().flatten().find(|r| !seen.contains(r)) {
                q.push_back((*x, *r));
                rest.remove(x);
            }
        }
        while let Some((x, r)) = q.pop_front() {
            self.hang(x, r);
            for y in self.out.get(&x).into_iter().flatten() {
                osis_base::costs::count("closure: removal steps", 1);
                if rest.remove(y) {
                    q.push_back((*y, x));
                }
            }
        }
        for x in &rest {
            osis_base::costs::count("closure: dropped", 1);
            self.unhang(x);
            self.reached.remove(x);
        }
        rest
    }
}

impl crate::engine::State {
    /// Whom whoever reads `t` may act as, `t`'s own actors and on (spec/actors.md §7).
    fn read_as_actors(&self, t: &Tid) -> BTreeMap<ActorId, Role> {
        self.behind(self.actors_of(t).into_iter().map(|f| (f, Role::Read)))
    }

    /// Whether the public reads `a`, as `a`'s role commits held here show it.
    pub(crate) fn public_reads(&self, a: &Tid) -> bool {
        self.grant_now(a, &ActorId::PUBLIC).is_some_and(|e| e.role >= Role::Read)
    }
}

/// Whether the node reads `t` (spec/sync-set.md §2-§3): holds it read, or held it read when it left
/// and has not released it.
pub(crate) fn reads(core: &crate::engine::State, t: &Tid) -> bool {
    let cl = &core.ix.closure;
    cl.reads_now(t) || cl.left_at(t) == Some(Class::Read)
}

/// How the node holds reached thing `x` (spec/sync-set.md §2): by its role there, whether or not a
/// key of it has come. None where `x`'s record is not held or its grants give no role. A destroyed thing is
/// held as any: what judges its destruction stays while something here reaches it (spec/history.md §11), or it
/// would be wanted, found and let go again without end.
fn class_of(st: &crate::engine::State, x: &Tid) -> Option<Class> {
    if *x == st.root() {
        return Some(Class::Read);
    }
    let role = st.created(x).and_then(|_| st.role_here(x))?;
    Some(if role >= Role::Read && !st.fork_pending(x) { Class::Read } else { Class::Kept })
}

/// The targets of `x`'s strongs, `x` aside: in its current values and in its held history, fires
/// included (`refs::kept`); of the node root, also the things of the links it is redeeming.
fn strongs_of(tx: &mut Tx<'_>, x: &Tid) -> Result<BTreeSet<Tid>> {
    let mut out: BTreeSet<Tid> = crate::engine::refs::from(&mut tx.txn, x)?.into_iter().filter(|r| crate::engine::refs::holds_target(r.kind, &r.ak)).map(|r| r.target).collect();
    out.extend(crate::engine::refs::kept::from(tx, x)?.into_iter().filter(|r| r.1 == RefKind::Strong).map(|r| r.0));
    if tx.core.root() == *x {
        out.extend(tx.core.followed.link_targets().copied());
    }
    out.remove(x);
    Ok(out)
}

/// Whether `x` holds a strong to `y` by its own data, in a current value or its held history.
fn writes_strong(tx: &mut Tx<'_>, x: &Tid, y: &Tid) -> Result<bool> {
    Ok(x != y && (crate::engine::refs::strong_from(tx, x, y)? || crate::engine::refs::kept::holds_from(tx, x, y, RefKind::Strong)?))
}

/// Whether the walk goes from `x` to `y`: by a strong, or the follow of a link being redeemed.
fn strong_to(tx: &mut Tx<'_>, x: &Tid, y: &Tid) -> Result<bool> {
    Ok(x != y && tx.core.root() == *x && tx.core.followed.is_link_target(y) || writes_strong(tx, x, y)?)
}

/// Brings the node closure up to date with what moved since the last settle (module doc): at each
/// transaction's end, and after an open.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    // the strongs held history holds, as its bodies moved
    crate::engine::refs::kept::settle(tx)?;
    // before the node's first start there is no node root to walk from
    if tx.core.created(&tx.core.root()).is_none() {
        return Ok(());
    }
    let mut f = std::mem::take(&mut tx.core.closure.closure_follow);
    let r = settle_with(tx, &mut f);
    tx.core.closure.closure_follow = f;
    r
}

fn settle_with(tx: &mut Tx<'_>, f: &mut Follow) -> Result<()> {
    let root = tx.core.root();
    f.acted = true;
    f.gone.clear();
    if std::mem::take(&mut f.reset) {
        f.class = Effects::new("closure: classes");
        tx.core.ix.closure.reached.iter().for_each(|t| f.class.want(*t));
    }
    // walked from nothing: the store was opened
    let afresh = !tx.core.ix.closure.reaches(&root);
    if afresh {
        tx.core.ix.closure.reached.insert(root);
        f.class.want(root);
    }
    loop {
        let rows: Vec<(Tid, Tid)> = tx.core.ix.closure.rows.iter().copied().collect();
        for (x, y) in &rows {
            tx.core.ix.closure.rows.remove(&(*x, *y));
            if tx.core.ix.closure.reads_now(x) {
                let on = strong_to(tx, x, y)?;
                link(tx, f, *x, *y, on)?;
            }
        }
        let due = f.class.due();
        if due.is_empty() && rows.is_empty() {
            break;
        }
        for t in due {
            judge(tx, f, t)?;
        }
    }
    let cl = &mut tx.core.ix.closure;
    for (t, c) in std::mem::take(&mut f.gone) {
        // read before kept: the units it was read in wait too
        let c = cl.left_at(&t).map_or(c, |was| was.min(c));
        cl.leaves(t, c);
    }
    // Invariant: content is held only of a thing the closure holds, or that left it, or a copy. So what an open
    // finds held beside these left before the stop: it waits again, and goes as any that leaves, not at once
    if afresh {
        let core = &*tx.core;
        let was: Vec<Tid> = core.ix.held.things().filter(|t| !crate::retention::needed::whole(core, t) && crate::retention::needed::holds_content(core, t)).copied().collect();
        for t in was {
            tx.core.ix.closure.leaves(t, Class::Read);
        }
    }
    f.open = true;
    Ok(())
}

/// Judges reached thing `t`'s class, its strongs followed while it is held read.
fn judge(tx: &mut Tx<'_>, f: &mut Follow, t: Tid) -> Result<()> {
    if !tx.core.ix.closure.reaches(&t) {
        f.class.unwant(&t);
        return Ok(());
    }
    let core = &*tx.core;
    let now = match f.class.settle(&t, || class_of(core, &t)) {
        Some((_, c)) => c,
        None => f.class.current(&t).flatten(),
    };
    let was = tx.core.ix.closure.class(&t);
    if was == now {
        return Ok(());
    }
    if let Some(w) = was {
        f.gone.entry(t).or_insert(w);
    }
    tx.core.ix.closure.set_class(t, now);
    if now == Some(Class::Read) {
        for y in strongs_of(tx, &t)? {
            link(tx, f, t, y, true)?;
        }
    } else if was == Some(Class::Read) {
        for y in tx.core.ix.closure.out.of(&t).iter().copied().collect::<Vec<_>>() {
            link(tx, f, t, y, false)?;
        }
    }
    Ok(())
}

/// The strong of read thing `x` to `y` is there (`on`) or not: the tree follows.
fn link(tx: &mut Tx<'_>, f: &mut Follow, x: Tid, y: Tid, on: bool) -> Result<()> {
    let cl = &mut tx.core.ix.closure;
    if on {
        if cl.out.insert(x, y) {
            cl.inn.insert(y, x);
            if !cl.reaches(&y) {
                cl.reached.insert(y);
                cl.hang(y, x);
                f.class.want(y);
            }
            if f.open {
                let held = f.gone.contains_key(&y);
                refetch(tx, y, held)?;
            }
        }
        return Ok(());
    }
    if !cl.out.remove(&x, &y) {
        return Ok(());
    }
    cl.inn.remove(&y, &x);
    if cl.parent.get(&y) != Some(&x) {
        return Ok(());
    }
    let root = tx.core.root();
    for t in tx.core.ix.closure.detach(root, y) {
        f.class.unwant(&t);
        let cl = &mut tx.core.ix.closure;
        if let Some(c) = cl.class(&t) {
            f.gone.entry(t).or_insert(c);
        }
        cl.set_class(t, None);
        // its strongs go to what went with it, or to what hangs from others
        for z in cl.out.of(&t).iter().copied().collect::<Vec<_>>() {
            cl.out.remove(&t, &z);
            cl.inn.remove(&z, &t);
        }
    }
    Ok(())
}

/// A new strong to `y`, which the node held as evidence alone or not at all when the transaction
/// began, unless the pass in flight brought `y`'s record while the node held none and nothing
/// of `y` was forgotten since (`Waits::brought`): `y`'s units are pulled anew from every source, so
/// what was forgotten of `y` is fetched again (spec/sync-judgement.md §4 Dropped bodies).
fn refetch(tx: &mut Tx<'_>, y: Tid, was_held: bool) -> Result<()> {
    let cl = &tx.core.ix.closure;
    if was_held || cl.holds(&y) || cl.left_at(&y).is_some() || tx.core.ix.needed.brought(&y) {
        return Ok(());
    }
    // a held commit that made `y`, whose part on it was never taken: nothing keeps its blobs out
    let made: Vec<osis_base::BlobId> = tx.core.carrying_record(&y).flat_map(|(c, _)| tx.core.ix.blob_parts.by().get(&c).into_iter().flatten().copied().collect::<Vec<_>>()).collect();
    for b in made {
        tx.blobs.unreceived(&b);
    }
    if tx.core.created(&y).is_some() {
        crate::flows::pull_anew(tx, &y)?;
    }
    Ok(())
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

/// Debug: the node closure as followed equals one walked afresh from the node root, its tree
/// hanging every thing reached from a referrer (`Engine::check_index`, `Engine::check_closure`).
pub(crate) fn check_whole(tx: &mut Tx<'_>) -> Result<()> {
    let n = tx.core.root();
    if tx.core.created(&n).is_none() {
        return Ok(());
    }
    let mut seen = BTreeSet::from([n]);
    let mut stack = vec![n];
    while let Some(t) = stack.pop() {
        let c = class_of(tx.core, &t);
        assert_eq!(tx.core.ix.closure.class(&t), c, "how {t} is held differs from what its role gives");
        if c == Some(Class::Read) {
            stack.extend(strongs_of(tx, &t)?.into_iter().filter(|y| seen.insert(*y)));
        }
    }
    let cl = &tx.core.ix.closure;
    assert_eq!(cl.reached.iter().copied().collect::<BTreeSet<_>>(), seen, "the node closure differs from one walked afresh");
    for t in seen.iter().filter(|t| **t != n) {
        let p = cl.parent.get(t);
        assert!(p.is_some_and(|p| cl.out.get(p).is_some_and(|o| o.contains(t))), "{t} hangs from {p:?}, which does not reach it");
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
    strong_in_closure(tx, t)
}

/// Whether a thing of the node closure holds a written strong to `t`, held or not.
fn strong_in_closure(tx: &mut Tx<'_>, t: &Tid) -> Result<bool> {
    for x in tx.core.ix.closure.inn.of(t).iter().copied().collect::<Vec<_>>() {
        if writes_strong(tx, &x, t)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The things this transaction's own commits made or wrote are in the node closure at its end, or it
/// is refused (spec/sync-set.md §2 Writing, Minting a thing). A hostile writer (`skip_writer_rules`)
/// checks nothing: a writer's rule.
pub(crate) fn check_written(tx: &mut Tx<'_>) -> Result<()> {
    let written = std::mem::take(&mut tx.core.work.wrote_on);
    let outside = |t: &&Tid| tx.core.created(t).is_some() && !tx.core.ix.closure.holds(t);
    match written.iter().find(outside).filter(|_| !tx.core.faults.skip_writer_rules) {
        Some(t) => Err(crate::error::Error::NotHeld(*t)),
        None => Ok(()),
    }
}

/// The readable closure of `t` (spec/sync-set.md §2): `t`, and each thing reached from it by
/// strongs through things every reader of `t` reads by `t`'s own actors or the public, that they so read, or may, its record forgotten here while a commit
/// that made it is held. The scope of `t`'s kept unit.
fn readable(tx: &mut Tx<'_>, t: &Tid) -> Result<BTreeSet<Tid>> {
    let mut seen = BTreeSet::from([*t]);
    let mut todo = vec![*t];
    let actors = tx.core.read_as_actors(t);
    while let Some(x) = todo.pop() {
        for y in strongs_of(tx, &x)? {
            if seen.contains(&y) {
                continue;
            }
            if tx.core.created(&y).is_some() && crate::keys::seeds::role_as(tx.core, &actors, &y, osis_perm::Side::Own) >= Some(Role::Read) {
                seen.insert(y);
                todo.push(y);
            } else if tx.core.created(&y).is_none() && tx.core.carrying_record(&y).any(|(c, ai)| tx.core.ix.commits.get(&c).is_some_and(|m| !m.is_dropped(ai))) {
                // released here and reached again: whether the keys open it is in the record that went with it,
                // which what this unit carries of it brings back
                seen.insert(y);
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
        osis_base::memo::Memo::get_in(self, |e| &e.core.closure.unit_of, t, |e| e.read(|tx| readable(tx, t)).map(Arc::new))
    }

    /// The scope of unit `u` (spec/sync.md §1): its thing for a thing unit, its thing's readable
    /// closure for a kept unit.
    pub fn scope(&mut self, u: &crate::sync::Unit) -> Result<Arc<BTreeSet<Tid>>> {
        match u {
            crate::sync::Unit::Thing(t) => Ok(Arc::new(BTreeSet::from([*t]))),
            crate::sync::Unit::Kept(t) => self.sync_unit(t),
            // a key unit holds no body
            crate::sync::Unit::Keys(_) => Ok(Arc::default()),
        }
    }

    /// Whether unit `u`'s scope is known whole here: no thing in it holds a part that may hold a
    /// strong as a header only (spec/sync-judgement.md §3). A role part holds none
    /// (spec/data-model.md §9).
    pub fn unit_settled(&mut self, u: &crate::sync::Unit) -> Result<bool> {
        let unit = self.scope(u)?;
        let strong = |ak: &osis_base::Ak| !osis_schema::core_types::is_role_aspect(ak.as_str());
        Ok(!unit.iter().any(|x| self.core.missing_on(x).any(|(ak, _)| strong(ak))))
    }

    /// The targets of `x`'s strongs the node does not hold (spec/sync-set.md §2 Not held): none
    /// when the node closure does not hold `x`. O(`x`'s strongs).
    pub fn not_held_from(&mut self, x: &Tid) -> Result<Vec<Tid>> {
        if !self.core.ix.closure.holds(x) {
            return Ok(Vec::new());
        }
        let x = *x;
        let ys: Vec<Tid> = self.read(|tx| strongs_of(tx, &x))?.into_iter().collect();
        Ok(ys.into_iter().filter(|y| !self.core.ix.closure.holds(y)).collect())
    }

    /// Those of `ys` that `x` strongly references and `not_held_from` would name: O(`ys`).
    pub fn not_held_among(&mut self, x: &Tid, ys: &BTreeSet<Tid>) -> Result<Vec<Tid>> {
        if !self.core.ix.closure.holds(x) {
            return Ok(Vec::new());
        }
        let x = *x;
        let ys: Vec<Tid> = ys.iter().filter(|y| !self.core.ix.closure.holds(y)).copied().collect();
        self.read(|tx| {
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

    /// Whether the node closure holds `t` (spec/sync-set.md §2).
    pub fn closure_holds(&self, t: &Tid) -> bool {
        self.core.ix.closure.holds(t)
    }

    /// Whether the node closure holds `t` by a written strong, not only by the follow of a link
    /// or locator being redeemed (`held_by_strong`): what redeeming it waits for.
    pub fn holds_by_strong(&mut self, t: &Tid) -> Result<bool> {
        let t = *t;
        self.read(|tx| held_by_strong(tx, &t))
    }

    /// Whether a thing of the node closure holds a written strong to `t`, whether or not the
    /// node closure holds `t` (one it was removed from stays wanted by it).
    pub fn strong_in_closure(&mut self, t: &Tid) -> Result<bool> {
        let t = *t;
        self.read(|tx| strong_in_closure(tx, &t))
    }

    /// Whether the node reads `t` (`reads`), not kept in a blind store.
    pub fn closure_reads(&self, t: &Tid) -> bool {
        reads(&self.core, t)
    }
}
