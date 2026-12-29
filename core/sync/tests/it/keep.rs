//! Keeping S in a blind store end to end, in a world of product nodes: what a revoked actor is served and drops,
//! what a blind store serves a reader, and what waits for a clock.

use crate::harness::World;
use osis_engine::sync::Holding;

// spec/sync-opens.md §6 Telling: as above, node 2 never having met node 1 before the revoke.
#[test]
fn a_reader_moves_a_revoked_store_it_never_showed_its_step() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Grantee, world_of};
    let mut w = world_of(0, 3, 3);
    w.expect_lost(1);
    w.cap = crate::harness::WIDE_CAP;
    w.partition(1, 2);
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Reads), Run]);
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::Kept(t);
    assert_eq!(w.store(1).holding(&s), Some(Holding::Kept));
    assert!(!w.store(1).entries(&s).unwrap().is_empty(), "node 1 keeps S");
    w.partition(0, 1);
    crate::harness::play(&mut w, &[Revoke(0, 0, Grantee::Node(1)), Run]);
    w.rejoin(1, 2);
    crate::harness::play(&mut w, &[Run]);
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "node 1 stopped: {} entries kept", w.store(1).entries(&s).unwrap().len());
}

// spec/sync-opens.md §6 Telling: node 0 lowers node 1 from write to sync and revokes it at once, while node 1 is
// still a reader source there: node 1 drops its copy.
#[test]
fn a_reader_moves_a_store_departed_before_it_kept_s_in_a_blind_store() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Grantee, world_of};
    let mut w = world_of(0, 2, 2);
    w.expect_lost(1);
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Run]);
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::Kept(t);
    crate::harness::play(&mut w, &[Lower(0, 0, Grantee::Node(1), Gives::Syncs), Revoke(0, 0, Grantee::Node(1)), Run]);
    assert!(w.store(1).entries(&s).unwrap().is_empty(), "node 1 stopped: {} entries kept", w.store(1).entries(&s).unwrap().len());
}


/// Each unit node `i` syncs, with the blobs it holds there.
fn held_blobs(w: &mut World, i: usize) -> std::collections::BTreeSet<(osis_blob::Unit, osis_base::BlobId)> {
    let units: Vec<osis_blob::Unit> = w.store(i).syncs().into_keys().collect();
    units.into_iter().flat_map(|s| w.store(i).entries(&s).unwrap().into_iter().map(move |e| (s, e.blob))).collect()
}

/// The commits of `blobs` as node `i` holds them (a blind store opens none but role entries).
fn commits_of(w: &mut World, i: usize, blobs: impl IntoIterator<Item = osis_base::BlobId>) -> std::collections::BTreeSet<osis_base::CommitId> {
    blobs.into_iter().filter_map(|b| w.engine(i).blob_commit(&b)).collect()
}

// spec/sync-set.md §2 (Units: a commit goes under every unit whose scope holds a thing it touches,
// T's kept unit's scope its readable closure): node 0 makes T and X, X written `k` times;
// node 1 keeps T in a blind store, node 2 (never meeting node 1, so holding no kept unit) reads T and X, and
// T reads X. Node 0 attaches X to T (T's strong to X): node 2, a reader of both, takes the
// strong's commit alone, and node 1 takes every body of X under T's kept unit, whatever `k`
// (fails with a kept unit carrying only its own thing's commits: node 1 takes the strong alone).
#[test]
fn an_attach_costs_its_size_only_toward_blind_stores_of_the_enclosing_bag() {
    use crate::harness::script::*;
    for k in [1, 4] {
        let mut w = crate::harness::history::world_of(0, 3, 3);
        let mut steps = vec![Partition(1, 2), New(0), New(0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Reads), Grant(0, 1, 2, Reads), Rotate(0, 0), Give(0, 1, Grantee::Thing(0), Reads)];
        steps.extend(std::iter::repeat_n(Write(0, 1), k));
        steps.push(Run);
        crate::harness::play(&mut w, &steps);
        let (t, x) = (w.history.things[0].0, w.history.things[1].0);
        let kept = osis_blob::Unit::Kept(t);
        let x_blobs: Vec<_> = w.store(0).entries(&osis_blob::Unit::Thing(x)).unwrap().into_iter().map(|e| e.blob).collect();
        let x_commits = commits_of(&mut w, 0, x_blobs);
        let (before1, before2) = (held_blobs(&mut w, 1), held_blobs(&mut w, 2));
        crate::harness::play(&mut w, &[Strong(0, Some(0), 1), Run]);
        let (after1, after2) = (held_blobs(&mut w, 1), held_blobs(&mut w, 2));
        assert!(!after2.iter().any(|(s, _)| *s == kept), "k {k}: node 2 holds no kept unit");
        let new2 = commits_of(&mut w, 0, after2.difference(&before2).map(|(_, b)| *b));
        assert_eq!(new2.len(), 1, "k {k}: node 2 takes one commit, the strong");
        assert!(!x_commits.contains(new2.first().unwrap()), "k {k}: the strong is no commit of X's");
        let had1 = commits_of(&mut w, 0, before1.iter().filter(|(s, _)| *s == kept).map(|(_, b)| *b));
        let new1 = commits_of(&mut w, 0, after1.difference(&before1).filter(|(s, _)| *s == kept).map(|(_, b)| *b));
        assert!(after1.difference(&before1).all(|(s, _)| *s == kept), "k {k}: node 1 takes nothing outside T's kept unit");
        let missing: Vec<_> = x_commits.iter().filter(|c| !had1.contains(c) && !new1.contains(c)).collect();
        assert!(missing.is_empty(), "k {k}: node 1 takes X's {} commits under T's kept unit: {} missing", x_commits.len(), missing.len());
        assert!(new1.difference(&x_commits).count() == 1 && new1.contains(new2.first().unwrap()), "k {k}: node 1 takes X and the strong alone");
    }
}

// spec/sync-judgement.md §2 Key units: node 1 keeps T in a blind store and node 2 reads it, reaching node 1 alone.
// Node 3, newly paired to T's admin account, gives the public sync on T: both judge the grant, by the
// account's key unit.
#[test]
fn a_blind_store_and_its_reader_judge_a_new_nodes_grant() {
    use crate::harness::script::*;
    let (mut w, t, _) = crate::harness::history::three(Reads, 2);
    w.cap = crate::harness::WIDE_CAP;
    w.partition(0, 2);
    crate::harness::play(&mut w, &[Pair(0), Partition(3, 2), Run, Give(3, 0, Grantee::Public, Syncs), Run]);
    for i in [0, 1, 2] {
        assert!(w.engine(i).grants(&t).contains_key(&osis_base::ActorId::PUBLIC), "node {i} judges node 3's grant");
    }
}

// spec/sync-judgement.md §2 Key units: T strongs D, which grants T read; node 1 keeps T in a blind store and node 2
// reads T and D, reaching node 1 alone. Node 4, newly paired to an account holding write on D, writes D: node 2
// takes it from T's kept unit with what judges it, and reads it.
#[test]
fn a_reader_served_by_a_blind_store_alone_judges_a_closure_things_other_writers() {
    use crate::harness::script::*;
    let mut w = crate::harness::history::world_of(0, 4, 4);
    w.cap = crate::harness::WIDE_CAP;
    let steps = [New(0), New(0), Grant(0, 0, 1, Syncs), Grant(0, 0, 2, Reads), Grant(0, 1, 2, Reads), Rotate(0, 0), Give(0, 1, Grantee::Thing(0), Reads), Strong(0, Some(0), 1), Grant(0, 1, 3, Writes), Run, Partition(2, 0), Partition(2, 3), Pair(3), Partition(2, 4), Run, Write(4, 1), Run];
    crate::harness::play(&mut w, &steps);
    let d = w.history.things[1].0;
    let want = crate::harness::history::reads(w.engine(4), &d).value;
    assert_eq!(crate::harness::history::reads(w.engine(0), &d).value, want, "node 0 reads node 4's write");
    assert_eq!(crate::harness::history::reads(w.engine(2), &d).value, want, "node 2 reads node 4's write by T's kept unit");
}

// spec/sync-opens.md §3 Roles: nodes 1 and 2 keep t in a blind store. Node 2, cut off, is revoked; node 0 writes
// t, then rotates it again. Node 2 comes back and meets node 1 alone: it is never served the write, learns its
// revoke and drops its copy.
#[test]
fn a_blind_store_serves_a_revoked_actor_its_revoke_alone() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, Grantee, world_of};
    let mut w = world_of(0, 3, 3);
    w.expect_lost(2);
    w.cap = crate::harness::WIDE_CAP;
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Syncs), Grant(0, 0, 2, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::Kept(t);
    for i in [1, 2] {
        assert_eq!(w.store(i).holding(&s), Some(Holding::Kept));
    }
    w.partition(0, 2);
    w.partition(1, 2);
    crate::harness::play(&mut w, &[Revoke(0, 0, Grantee::Node(2)), Run]);
    let c = w.set_value(0, t, "after").unwrap();
    w.run();
    let after: Vec<_> = w.engine(0).commit_blobs(&c).unwrap().iter().copied().filter(|b| w.store(1).entry(&s, b).unwrap().is_some()).collect();
    assert!(!after.is_empty(), "node 1 logs the write");
    crate::harness::play(&mut w, &[Rotate(0, 0), Run]);
    assert!(!w.store(2).entries(&s).unwrap().is_empty(), "node 2 still keeps t");
    w.rejoin(1, 2);
    let until = w.now().0 + 60_000;
    while w.now().0 < until && w.step_or_wake() {
        let held: Vec<_> = w.store(2).entries(&s).unwrap_or_default().into_iter().map(|e| e.blob).filter(|b| after.contains(b)).collect();
        assert!(held.is_empty(), "node 2 was served what was written after its revoke: {held:?}");
    }
    let account = w.node(2).account.unwrap().actor;
    assert!(!w.engine(2).grants(&t).contains_key(&account), "node 2 knows its revoke");
    assert!(w.store(2).entries(&s).unwrap_or_default().is_empty(), "node 2 dropped its copy");
}

// spec/sync-judgement.md §1 (Unjudged blobs), spec/commits.md §4 (Pending storage): node 0 writes
// t with its clock a day ahead, cut off from readers 1 and 2, which are handed its entry and pend
// the write. They show it to each other alone: each drops its entry after a pass, its pending
// copy carried while the other shows it, so neither fetches it back from the other
// (else it is passed round for good) and both let it go. Node 0 back, its showing
// carries the copy: fetched once, its entry gone after a pass, and it applies and is logged once
// the clocks reach it.
#[test]
fn readers_pending_an_entry_let_it_go_and_take_it_back_once_it_applies() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    const DAY: u64 = 86_400_000;
    let mut w = world_of(0, 3, 3);
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Reads), Run]);
    let t = w.history.things[0].0;
    let s = osis_blob::Unit::Thing(t);
    w.partition(0, 1);
    w.partition(0, 2);
    w.skew(0, DAY as i64);
    let c = w.set_value(0, t, "ahead").expect("written");
    w.run();
    let blobs = w.engine(0).commit_blobs(&c).unwrap();
    let (b, e) = blobs.iter().find_map(|b| Some((*b, w.store(0).entry(&s, b).unwrap()?))).expect("node 0 logged it");
    let bytes = w.bytes(0, &b).expect("its bytes");
    for i in [1, 2] {
        w.store(i).clone().log(&s, osis_sync::types::Entry { own: false, ..e.clone() }, Some(bytes.clone())).unwrap();
        // a start opens what its store holds
        w.power_off(i);
        w.power_on(i);
    }
    // any blob of it, node 0's or one a reader sealed
    let logged = |w: &mut World, i: usize| w.engine(i).commit_blobs(&c).unwrap().iter().chain(blobs.iter()).any(|b| w.store(i).entry(&s, b).unwrap().is_some());
    w.run();
    for i in [1, 2] {
        assert!(!w.engine(i).pends(&c) && !logged(&mut w, i), "node {i} let it go");
    }
    w.heal();
    w.run();
    for i in [1, 2] {
        assert!(w.engine(i).pends(&c), "node {i}: node 0's showing carries it");
        assert!(!logged(&mut w, i), "node {i}: its entry left after a pass");
    }
    w.jump(DAY);
    for i in [1, 2] {
        assert!(w.engine(i).holds_commit(&c) && logged(&mut w, i), "node {i} applied and logged it");
    }
}

// spec/commits.md §4 (Pending storage): a pending copy kept by a source's showing alone goes once
// that showing does, a restart between: node 1 reads t, node 2 keeps it in a blind store and holds
// node 0's write from a day ahead, which node 1 pends and, after a pass, keeps by node 2's showing
// alone. Restarted, then node 2's entry gone, node 1 lets the copy go (else it held it for good:
// nothing followed the showing after the start).
#[test]
fn a_pending_copy_kept_by_a_showing_goes_with_it_across_a_restart() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, world_of};
    const DAY: u64 = 86_400_000;
    let mut w = world_of(0, 3, 3);
    crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Reads), Grant(0, 0, 2, Gives::Syncs), Run]);
    let t = w.history.things[0].0;
    w.partition(0, 1);
    w.skew(0, DAY as i64);
    let c = w.set_value(0, t, "ahead").expect("written");
    w.run();
    w.partition(0, 2);
    let b = w.engine(1).commit_blobs(&c).unwrap()[0];
    let under = w.store(2).naming(&b).unwrap();
    assert!(!under.is_empty(), "node 2 holds it");
    assert!(w.engine(1).pends(&c) && !w.store(1).named(&b).unwrap(), "node 1 keeps the copy, its entry gone");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(w.engine(1).pends(&c), "node 2 still shows it");
    for u in under {
        w.store(2).clone().unlog_entry(&u, &b).unwrap();
    }
    w.run();
    assert!(!w.engine(1).pends(&c), "node 1 let the copy go with node 2's showing");
}


// notes/sync-store.md, Blobs the engine makes again; spec/actors.md §7 Told: a node holds what a succession tells once, its blob made
// again of that, whoever it is and across a restart; whoever comes later gets it all the same, and it goes with the set it is of.
#[test]
fn what_a_succession_tells_is_kept_once() {
    use crate::harness::{grant, hold, make};
    use osis_commit::RecordId;
    let mut w = World::new(0);
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, _| true);
    w.add_node();
    w.run();
    let out: Vec<usize> = (0..2).map(|_| w.pair(0)).collect();
    let (near, late) = (w.add_node(), w.add_node());
    w.run();
    for (i, j) in (0..5).flat_map(|i| (0..5).map(move |j| (i, j))).filter(|(i, j)| i != j) {
        w.discover(i, j);
    }
    let (a, t) = (w.node(0).account.unwrap(), make(&mut w, 0));
    let shares = |w: &mut World, i: usize| {
        let to = w.node(i).account.unwrap().actor;
        w.told(0, t, to, &grant(osis_base::Role::Read)).unwrap();
        hold(w, i, t);
        w.run();
    };
    shares(&mut w, near);
    let revokes = |w: &mut World, i: usize| {
        let root = w.engine(i).node_actor();
        w.write(0, |e| e.lower(&a.thing, &osis_engine::flows::Lowering { actor: root, new: None, retain: None })).unwrap();
        w.run();
        w.advance(60_000);
    };
    // the blobs node `i` has of what F's successions tell, each whether its bytes are kept beside
    let told = |w: &mut World, i: usize| -> Vec<bool> {
        let s = osis_blob::Unit::Keys(a.actor);
        let (mut out, store) = (vec![], w.store(i).clone());
        for e in store.entries(&s).unwrap() {
            if matches!(w.engine(i).record_blob(&e.blob), Some(RecordId::Told(_))) {
                let made = osis_sync::store::blob_bytes(w.engine(i), &store, &e.blob).unwrap().expect("its bytes");
                assert_eq!((osis_blob::blob_id(&made), store.blob_len(&e.blob).unwrap()), (e.blob, Some(made.len() as u64)));
                out.push(store.kept_bytes(&e.blob).unwrap().is_some());
            }
        }
        out
    };
    revokes(&mut w, out[0]);
    assert_eq!([0, near].map(|i| told(&mut w, i)), [vec![false], vec![false]], "made here, and taken");
    w.power_off(near);
    w.power_on(near);
    w.partition(0, late);
    w.run();
    assert_eq!(told(&mut w, near), [false], "after a restart");
    w.rejoin(0, late);
    shares(&mut w, late);
    assert_eq!(told(&mut w, late), [false], "given on");
    revokes(&mut w, out[1]);
    assert_eq!([0, near, late].map(|i| told(&mut w, i)), [vec![false], vec![false], vec![false]], "the one of the last set alone");
}
