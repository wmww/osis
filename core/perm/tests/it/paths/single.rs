//! The walk by components reads exactly as the walk with partitioning off (`Paths::single`: every
//! part walked in one component): a part's verdict reads only its own component
//! (notes/perm-paths.md, Components). Compared on every differential world kind and on random
//! part soups, from scratch, after arrival in a shuffled order and after forgetting half.
//! spec/permissions.md §5.1, §5.2.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use super::incremental::{in_every_order, reading, Tracked};
use super::{cid, commit, input, ms, rules, t, MODES};
use crate::common::{seeded, sharded};
use osis_base::Tid;
use osis_base::{Ak, CommitId, Holder, PurgeBy, Role, Ts};
use osis_perm::paths::{Commit, Delta, DeltaClass, GrantWrite, Fact, Holding, Key, MemStore, NameKey, Names, Pair, Part, PartKind, Paths, Right, Status, Store};
use std::ops::Bound;
use osis_perm::{Grant, WriteId};
use std::sync::Arc;
use roles_model::paths as m;
use roles_model::Rng;
use std::collections::{BTreeMap, BTreeSet};

/// Where the walk by components and the single walk read `commits` otherwise (statuses,
/// histories, finals, verdicts, copies, purges, first points, counting entries, void trusted
/// writes, and with `disputes` the dispute set): the first difference.
pub(super) fn differs(a: &mut Paths, b: &mut Paths, disputes: bool) -> Option<String> {
    if reading(a) != reading(b) {
        let (ra, rb) = (reading(a), reading(b));
        let what = if ra.0 != rb.0 {
            let d: Vec<_> = ra.0.iter().filter(|(k, v)| rb.0.get(k) != Some(v)).map(|(k, v)| (k, v, rb.0.get(k))).collect();
            format!("statuses {d:?}")
        } else if ra.3 != rb.3 {
            "verdicts".into()
        } else {
            "histories, finals, copies, purges or first points".into()
        };
        return Some(what);
    }
    if a.void_trusted() != b.void_trusted() {
        return Some(format!("void trusted {:?} / {:?}", a.void_trusted(), b.void_trusted()));
    }
    if disputes {
        let (da, db) = (a.disputes(), b.disputes());
        if da != db {
            return Some(format!("disputes {da:?} / {db:?}"));
        }
        // the switches leave the reading as it was
        if differs(a, b, false).is_some() {
            return Some("the reading after disputes".into());
        }
    }
    None
}

/// `commits` from scratch, in a shuffled arrival, and with a shuffled half forgotten: the walk by
/// components against the single walk of the same held set.
pub(super) fn alike(records: &BTreeMap<Tid, Holder>, trust: &BTreeSet<WriteId>, commits: &[Commit], seed: u64, disputes: bool) -> Option<String> {
    let mut one = Paths::single(records, trust.clone());
    one.add(commits);
    let mut by = Paths::evaluate(records, trust.clone(), commits);
    if let Some(d) = differs(&mut by, &mut one, disputes) {
        return Some(format!("from scratch: {d}"));
    }
    let mut rng = Rng(seed);
    let order = rng.perm(commits.len());
    let mut p = Paths::new(records, trust.clone());
    for &k in &order {
        p.add(std::slice::from_ref(&commits[k]));
    }
    if let Some(d) = differs(&mut p, &mut one, false) {
        return Some(format!("arrival {order:?}: {d}"));
    }
    let gone: Vec<usize> = order.iter().copied().filter(|&k| k % 2 == seed as usize % 2).collect();
    p.forget(&gone.iter().map(|&k| commits[k].id).collect::<Vec<_>>());
    let rest: Vec<Commit> = (0..commits.len()).filter(|k| !gone.contains(k)).map(|k| commits[k].clone()).collect();
    let mut one = Paths::single(records, trust.clone());
    one.add(&rest);
    differs(&mut p, &mut one, disputes).map(|d| format!("forgetting {gone:?}: {d}"))
}

/// A comparison of two walks over `(records, trust, commits, seed, disputes)`: the first
/// difference.
pub(super) type Alike = fn(&BTreeMap<Tid, Holder>, &BTreeSet<WriteId>, &[Commit], u64, bool) -> Option<String>;

/// `alike` over tiny worlds of every kind, story worlds at every node, content worlds and soups
/// from `start`: the failures, at most three.
pub(super) fn run(start: u64, n: u64, alike: Alike) -> Vec<String> {
    let mut fails = vec![];
    let mut note = |f: Option<String>, what: &dyn Fn() -> String| {
        if let Some(d) = f {
            fails.push(format!("{}: {d}", what()));
        }
    };
    for mode in MODES {
        for i in start..start + n {
            let t = m::tiny_world(i, mode, &rules());
            let inp = input(&t.w, &t.v);
            note(alike(&inp.records, &inp.trust, &inp.commits, i, i % 4 == 0), &|| format!("tiny {mode:?} world {i}\n{}", m::tiny_trace(&t.w)));
        }
    }
    for i in start..start + n {
        let (w, v) = super::content::world(i);
        let w = super::as_known(&w, &v);
        let inp = input(&w, &v);
        note(alike(&inp.records, &inp.trust, &inp.commits, i, i % 4 == 0), &|| format!("content world {i}\n{}", m::tiny_trace(&w)));
        let (records, commits) = super::shapes::soup(i);
        note(alike(&records, &BTreeSet::new(), &commits, i, true), &|| format!("soup {i}\n{commits:#?}"));
        // a soup under its first grant-class part trusted
        let p = Paths::evaluate(&records, BTreeSet::new(), &commits);
        if let Some(id) = p.statuses().into_keys().next() {
            note(alike(&records, &BTreeSet::from([id]), &commits, i, false), &|| format!("soup {i} trusting {id:?}\n{commits:#?}"));
        }
    }
    for i in start..start + n.div_ceil(20) {
        let s = m::random_world(i, &m::Rules::fixed());
        for node in s.honest().into_iter().chain(s.untrusting()) {
            if !s.sync.contains_key(&node) {
                continue;
            }
            let v = s.view(node, &m::Rules::fixed());
            let w = super::as_known(&s.w, &v);
            let inp = input(&w, &v);
            note(alike(&inp.records, &inp.trust, &inp.commits, i, false), &|| format!("story world {i} node {node}"));
        }
    }
    fails.truncate(3);
    fails
}

// notes/perm-paths.md, Components: a part's verdict reads only its component, so the walk by
// components reads every world as the single walk does, from scratch, on arrival and on forgetting.
#[test]
#[ignore = "property"]
fn paths_components_agree_plain() {
    let f = run(0, 60, alike);
    assert!(f.is_empty(), "{}", f.join("\n"));
}

// As above, more worlds (a property).
#[test]
#[ignore = "property"]
fn paths_components_agree_large() {
    let f: Vec<String> = sharded(100_000, 0x5eed_0a1e, |n, seed| run(seeded(seed) % (1 << 40), n.div_ceil(9), alike)).concat();
    assert!(f.is_empty(), "{}", f.join("\n"));
}

/// A store returning every lookup in the reverse of `MemStore`'s order (the trait promises no
/// order), and keeping the addenda verdicts the walk writes as any store does.
#[derive(Clone, Default)]
struct Reversed(MemStore);

fn rev(mut v: Vec<WriteId>) -> Vec<WriteId> {
    v.reverse();
    v
}

impl Store for Reversed {
    fn put(&mut self, f: Fact, carries: &[CommitId]) {
        self.0.put(f, carries)
    }
    fn remove(&mut self, id: &WriteId) -> Option<Fact> {
        self.0.remove(id)
    }
    fn get(&self, id: &WriteId) -> Option<Fact> {
        self.0.get(id)
    }
    fn of_commit(&self, c: &CommitId, on: Option<&Tid>) -> Vec<WriteId> {
        rev(self.0.of_commit(c, on))
    }
    fn listing(&self, c: &CommitId) -> Vec<WriteId> {
        rev(self.0.listing(c))
    }
    fn carrying(&self, c: &CommitId) -> Vec<WriteId> {
        rev(self.0.carrying(c))
    }
    fn carried(&self, s: &WriteId) -> Vec<CommitId> {
        let mut v = self.0.carried(s);
        v.reverse();
        v
    }
    fn carry(&mut self, s: &WriteId, c: CommitId, on: bool) {
        self.0.carry(s, c, on)
    }
    fn latest(&self, key: &NameKey, holding: Holding) -> Option<Ts> {
        self.0.latest(key, holding)
    }
    fn requests_through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
        rev(self.0.requests_through(e, from, to))
    }
    fn right(&self, id: &WriteId) -> Right {
        self.0.right(id)
    }
    fn set_right(&mut self, id: &WriteId, right: Right) {
        self.0.set_right(id, right)
    }
    fn own_covers(&self, signer: &Tid) -> Vec<WriteId> {
        rev(self.0.own_covers(signer))
    }
    fn addenda_through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
        rev(self.0.addenda_through(e, from, to))
    }
    fn through(&self, e: &Pair, from: Bound<Key>, to: Bound<Key>) -> Vec<WriteId> {
        rev(self.0.through(e, from, to))
    }
    fn valid_addendum(&self, id: &WriteId) -> bool {
        self.0.valid_addendum(id)
    }
    fn set_valid_addendum(&mut self, id: &WriteId, valid: bool) {
        self.0.set_valid_addendum(id, valid)
    }
    fn all(&self) -> Vec<WriteId> {
        rev(self.0.all())
    }
}

// notes/perm-paths.md, The delta-facts seam: the walk reads the same through any store keeping
// the trait's contract, whatever order its lookups return in: content worlds and soups through
// `Reversed`, from scratch and on a shuffled arrival with half forgotten, against `MemStore`.
#[test]
fn any_lookup_order_reads_alike() {
    for i in 0..120 {
        let (w, v) = super::content::world(i);
        let w = super::as_known(&w, &v);
        let inp = input(&w, &v);
        let (s, c) = super::shapes::soup(i);
        for (records, trust, commits) in [(&inp.records, &inp.trust, &inp.commits), (&s, &BTreeSet::new(), &c)] {
            let mut p = Paths::with_store(records, trust.clone(), Reversed::default());
            let order = Rng(i).perm(commits.len());
            for &k in &order {
                p.add(std::slice::from_ref(&commits[k]));
            }
            assert!(reading(&p) == reading(&Paths::evaluate(records, trust.clone(), commits)), "world {i}");
            let gone: Vec<CommitId> = order.iter().filter(|&&k| k % 2 == 0).map(|&k| commits[k].id).collect();
            p.forget(&gone);
            let rest: Vec<Commit> = commits.iter().filter(|c| !gone.contains(&c.id)).cloned().collect();
            assert!(reading(&p) == reading(&Paths::evaluate(records, trust.clone(), &rest)), "world {i}, forgetting");
        }
    }
}

/// A grant write on `on` along `path` setting `holder` to `role` (none: a removal), its frontier
/// listing `list`.
fn ew(on: u32, path: &[u32], holder: u32, role: Option<Role>, list: &[u64]) -> Part {
    let frontier = Some(Arc::new(super::whole(&[H, M, X, Y, Z, W, A, B, C, N].map(t), list.iter().map(|&c| cid(c)))));
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Grant(GrantWrite { holder: Holder::Thing(t(holder)), value: role.map(Grant::new), frontier }) }
}

fn role_delta(on: u32, path: &[u32]) -> Part {
    let d = Delta { aspect: Ak::new("keys.0").unwrap(), needs: Role::Write, purge_author: 0, purge_by: PurgeBy::AuthorOrAdmin, class: DeltaClass::RoleClass };
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Delta(d) }
}

const H: u32 = 1;
const M: u32 = 2;
const X: u32 = 3;
const Y: u32 = 4;
const Z: u32 = 5;
const W: u32 = 6;
/// A, B and C minted by H; N by M.
const A: u32 = 10;
const B: u32 = 11;
const C: u32 = 12;
const N: u32 = 20;

fn recs() -> BTreeMap<Tid, Holder> {
    super::hand_records([(t(A), t(H)), (t(B), t(H)), (t(C), t(H)), (t(N), t(M))])
}

/// A world of every forget case: a lowering with drops (5, dropping X's grant of Y), a lowering
/// judged void against the grant it rests on (6), a part joining two components (4: H on B along
/// [A]), a commit writing two components (7), a role-class delta on a component of its own (9).
fn forget_world() -> Vec<Commit> {
    let admin = Some(Role::Admin);
    vec![
        commit(1, ms(1), H, vec![ew(A, &[], X, admin, &[])]),
        commit(2, ms(2), X, vec![ew(A, &[], Y, admin, &[])]),
        commit(3, ms(2), H, vec![ew(B, &[], A, admin, &[])]),
        commit(4, ms(3), H, vec![ew(B, &[A], W, Some(Role::Write), &[])]),
        commit(5, ms(5), H, vec![ew(A, &[], X, None, &[])]),
        commit(6, ms(4), Y, vec![ew(A, &[], X, None, &[])]),
        commit(7, ms(6), H, vec![ew(A, &[], Z, admin, &[]), ew(C, &[], Z, admin, &[])]),
        commit(8, ms(1), M, vec![ew(N, &[], A, admin, &[])]),
        commit(9, ms(3), X, vec![role_delta(N, &[A])]),
    ]
}

/// Over every subset of `commits` forgotten at once from all held, under `trust`: `Changed` exact,
/// the reading (void trusted writes too) as from scratch over the rest and
/// as the single walk; then added again in reverse order, each `Changed` exact, as all held.
fn every_forget(trust: &BTreeSet<WriteId>, commits: &[Commit]) {
    let n = commits.len();
    let full = Tracked::new(Paths::evaluate(&recs(), trust.clone(), commits));
    for mask in 0u32..1 << n {
        let gone: Vec<usize> = (0..n).filter(|k| mask >> k & 1 == 1).collect();
        let rest: Vec<Commit> = (0..n).filter(|k| mask >> k & 1 == 0).map(|k| commits[k].clone()).collect();
        let mut t = full.clone();
        assert_eq!(t.step(|p| p.forget(&gone.iter().map(|&k| commits[k].id).collect::<Vec<_>>())), None, "forgetting {gone:?} under {trust:?}");
        let mut scratch = Paths::evaluate(&recs(), trust.clone(), &rest);
        assert_eq!(differs(&mut t.p, &mut scratch, mask % 61 == 0), None, "forgetting {gone:?} under {trust:?}");
        let mut one = Paths::single(&recs(), trust.clone());
        one.add(&rest);
        assert_eq!(differs(&mut t.p, &mut one, false), None, "forgetting {gone:?} under {trust:?}, single");
        for &k in gone.iter().rev() {
            assert_eq!(t.step(|p| p.add(std::slice::from_ref(&commits[k]))), None, "adding {k} again after {gone:?} under {trust:?}");
        }
        assert!(t.r == full.r && t.p.void_trusted() == full.p.void_trusted(), "re-added {gone:?} under {trust:?}");
    }
}

// notes/perm-paths.md, Forget and update: every subset of a world of every forget case forgotten
// (a lowering's drops coming back, a void lowering's grant gone, the joining part of a merged
// component, a commit writing two components, a trusted write)
// reads as from scratch over the rest and as the single walk, and added again as never forgotten.
#[test]
fn every_forget_of_a_world_of_every_case_reads_as_from_scratch() {
    let c = forget_world();
    let p = Paths::evaluate(&recs(), BTreeSet::new(), &c);
    // the cases are there: 5 drops 2, 6 void, 4 applied joining A and B
    assert_eq!((p.status(&WriteId(cid(2), 0)), p.status(&WriteId(cid(6), 0)), p.status(&WriteId(cid(4), 0))), (Some(Status::Dropped), Some(Status::Void), Some(Status::Applied)));
    for trust in [BTreeSet::new(), BTreeSet::from([WriteId(cid(5), 0)]), BTreeSet::from([WriteId(cid(6), 0)])] {
        every_forget(&trust, &c);
    }
}

/// A `doc.0` delta on `on` along `path` of `purge_by`, its signer its purge author.
fn doc(on: u32, path: &[u32], purge_by: PurgeBy) -> Part {
    let d = Delta { aspect: Ak::new("doc.0").unwrap(), needs: Role::Write, purge_author: 0, purge_by, class: DeltaClass::Plain };
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Delta(d) }
}

/// A purge request on `on` along `path` naming `names` on `doc.0` (a destruction: on `created.0`).
fn req(on: u32, path: &[u32], names: Names) -> Part {
    let aspect = Ak::new(if names == Names::Destroy { "created.0" } else { "doc.0" }).unwrap();
    let d = Delta { aspect, needs: Role::Write, purge_author: 0, purge_by: PurgeBy::AuthorOrAdmin, class: DeltaClass::Purge { names } };
    Part { on: t(on), path: path.iter().map(|&x| t(x)).collect(), direct: 0, kind: PartKind::Delta(d) }
}

/// A world of every purge case (spec/permissions.md §6): H grants X admin on A (1); H's `writer` delta on A
/// (2); X's request by aspect (3) and destruction of A (4); H removes X listing nothing (5: it takes
/// both rights, dropping the destruction, a closing part); H grants X admin again (6: the request
/// re-granted, as edits made before the cut would be; the dropped destruction stays dropped).
fn purge_world() -> Vec<Commit> {
    let admin = Some(Role::Admin);
    vec![
        commit(1, ms(1), H, vec![ew(A, &[], X, admin, &[])]),
        commit(2, ms(2), H, vec![doc(A, &[], PurgeBy::Writer)]),
        commit(3, ms(3), X, vec![req(A, &[], Names::Aspect)]),
        commit(4, ms(4), X, vec![req(A, &[], Names::Destroy)]),
        commit(5, ms(5), H, vec![ew(A, &[], X, None, &[])]),
        commit(6, ms(6), H, vec![ew(A, &[], X, admin, &[])]),
    ]
}

// spec/permissions.md §6: purges a reading, restore: in every arrival order and under every
// subset of the purge world forgotten, purges read as from scratch, `Changed` exact (each request
// whose right moved reported by its scope), the single walk alike; the removal takes both
// requests' rights and the re-grant gives the request's back.
#[test]
fn every_order_and_forget_of_a_purge_world_reads_as_from_scratch() {
    let c = purge_world();
    let d = WriteId(cid(2), 0);
    let read = |cs: &[Commit]| Paths::evaluate(&recs(), BTreeSet::new(), cs).purged().contains(&d);
    let without = |gone: &[u64]| c.iter().filter(|x| !gone.iter().any(|g| x.id == cid(*g))).cloned().collect::<Vec<_>>();
    assert!(read(&c) && !read(&without(&[6])) && !read(&without(&[3, 6])) && read(&without(&[3, 5, 6])));
    assert!(!read(&without(&[4, 6])) && read(&without(&[4])) && read(&without(&[4, 5])) && !read(&without(&[3])));
    for trust in [BTreeSet::new(), BTreeSet::from([WriteId(cid(5), 0)])] {
        every_forget(&trust, &c);
    }
    let scratch = reading(&Paths::evaluate(&recs(), BTreeSet::new(), &c));
    in_every_order(&recs(), &c, |t, order| assert!(t.r == scratch, "order {order:?}"));
}

/// A destruction racing cuts of its path on a grant on another thing (spec/permissions.md §6 Destruction:
/// such a cut reads as for any request): M grants A admin on N (1); H grants X admin on A (2); M's
/// `writer` delta on N (3); X destroys N along [A] at 5 (4); H's removal of X from A backdated to
/// 4 listing nothing (5: ordered before the destruction, it takes the right); H's removal of X at
/// 6 listing the destruction (6: it keeps it).
fn destruction_race() -> Vec<Commit> {
    let admin = Some(Role::Admin);
    vec![
        commit(1, ms(1), M, vec![ew(N, &[], A, admin, &[])]),
        commit(2, ms(1), H, vec![ew(A, &[], X, admin, &[])]),
        commit(3, ms(2), M, vec![doc(N, &[], PurgeBy::Writer)]),
        commit(4, ms(5), X, vec![req(N, &[A], Names::Destroy)]),
        commit(5, ms(4), H, vec![ew(A, &[], X, None, &[])]),
        commit(6, ms(6), H, vec![ew(A, &[], X, None, &[4])]),
    ]
}

// spec/permissions.md §6: Destruction, a cut of its path on another thing's grant reads as for
// any request, in every arrival order and under every subset forgotten: the backdated removal
// ordered before the destruction takes it (the later one's list cannot give back what was never
// held); without it, the later removal keeps it by its list, and takes it listing nothing.
#[test]
fn every_order_and_forget_of_a_destruction_racing_a_cut_reads_as_from_scratch() {
    let c = destruction_race();
    let d = WriteId(cid(3), 0);
    let read = |cs: &[Commit]| Paths::evaluate(&recs(), BTreeSet::new(), cs).purged().contains(&d);
    let without = |gone: &[u64]| c.iter().filter(|x| !gone.iter().any(|g| x.id == cid(*g))).cloned().collect::<Vec<_>>();
    assert!(!read(&c) && read(&without(&[5])) && read(&without(&[5, 6])) && !read(&without(&[4])));
    let mut unlisted = without(&[5]);
    unlisted.retain(|x| x.id != cid(6));
    unlisted.push(commit(6, ms(6), H, vec![ew(A, &[], X, None, &[])]));
    assert!(!read(&unlisted));
    for trust in [BTreeSet::new(), BTreeSet::from([WriteId(cid(6), 0)])] {
        every_forget(&trust, &c);
    }
    let scratch = reading(&Paths::evaluate(&recs(), BTreeSet::new(), &c));
    in_every_order(&recs(), &c, |t, order| assert!(t.r == scratch, "order {order:?}"));
}

// A frontier leaf arriving (`Paths::sync`) that makes a lowering list what it dropped, and going again:
// each as from scratch, `Changed` exact, under every trust of the world.
#[test]
fn a_leaf_arriving_that_lists_a_drop_reads_as_from_scratch() {
    let c = forget_world();
    let mut listing = c.clone();
    listing[4] = commit(5, ms(5), H, vec![ew(A, &[], X, None, &[2])]);
    for trust in [BTreeSet::new(), BTreeSet::from([WriteId(cid(5), 0)])] {
        let mut t = Tracked::new(Paths::evaluate(&recs(), trust.clone(), &c));
        for (now, version) in [(&listing, &listing[4]), (&c, &c[4])] {
            assert_eq!(t.renewing(&BTreeSet::from([cid(5)]), |p| p.sync(&[], &[], &[], std::slice::from_ref(version), &Default::default())), None);
            let mut scratch = Paths::evaluate(&recs(), trust.clone(), now);
            assert_eq!(differs(&mut t.p, &mut scratch, true), None);
        }
        assert_eq!(Paths::evaluate(&recs(), trust.clone(), &listing).status(&WriteId(cid(2), 0)), Some(Status::Applied));
    }
}

// notes/perm-paths.md, Components: parts join in any order. A chain of grants each resting on
// the one before (X grants Y, Y grants Z), two writes each resting on the other's grant (Q grants
// W, W grants Q: neither live while nothing else sets those grants), and H's grant of Q backdated
// before both, which makes the pair live at once: every arrival order reads as from scratch and as
// the single walk, each `Changed` exact.
#[test]
fn liveness_reads_alike_in_every_arrival_order() {
    const Q: u32 = 7;
    let admin = Some(Role::Admin);
    let c = vec![
        commit(1, ms(1), H, vec![ew(A, &[], X, admin, &[])]),
        commit(2, ms(2), X, vec![ew(A, &[], Y, admin, &[])]),
        commit(3, ms(3), Y, vec![ew(A, &[], Z, admin, &[])]),
        commit(4, ms(2), Q, vec![ew(A, &[], W, admin, &[])]),
        commit(5, ms(3), W, vec![ew(A, &[], Q, admin, &[])]),
        commit(6, ms(1), H, vec![ew(A, &[], Q, admin, &[])]),
    ];
    let mut scratch = Paths::evaluate(&recs(), BTreeSet::new(), &c);
    assert!((1..=6).all(|k| scratch.status(&WriteId(cid(k), 0)) == Some(Status::Applied)));
    let pair = Paths::evaluate(&recs(), BTreeSet::new(), &c[3..5]);
    assert!(pair.statuses().values().all(|s| *s == Status::Unapplied));
    in_every_order(&recs(), &c, |t, order| assert_eq!(differs(&mut t.p, &mut scratch, false), None, "order {order:?}"));
    assert_eq!(alike(&recs(), &BTreeSet::new(), &c, 3, true), None);
}

// notes/perm-paths.md, Components: a part that cannot apply (B holds nothing on A,
// so its path through [A] waits) ordered before a lowering already judged on a grant it rests on
// (H's removal of A's record grant on T1, by H's marked direct hop) is put in question by that
// lowering as from scratch: its component is walked again from it. Arriving last, it was left
// out of the lowering's drops.
#[test]
fn a_part_arriving_before_a_judged_lowering_is_dropped_by_it() {
    let mut w = m::account();
    let g = w.push(m::H, 1, &[m::A], m::T1, m::Kind::set(m::H, roles_model::Role::Admin));
    w.push_marked(m::H, 6, &[], m::T1, m::Kind::set(m::A, roles_model::Role::None).listing(w.cut(&[g])), &[0]);
    let late = w.push(m::B, 2, &[m::A], m::T1, m::Kind::set(m::N5, roles_model::Role::None));
    let inp = input(&w, &m::View::all(&w));
    let mut one = Paths::single(&inp.records, BTreeSet::new());
    one.add(&inp.commits);
    let mut p = Paths::new(&inp.records, BTreeSet::new());
    for c in &inp.commits {
        p.add(std::slice::from_ref(c));
    }
    let id = inp.ids[&late];
    assert_eq!((p.status(&id), one.status(&id)), (Some(Status::Dropped), Some(Status::Dropped)));
}
