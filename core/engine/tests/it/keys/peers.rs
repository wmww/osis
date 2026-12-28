//! What the grants say between two nodes (spec/sync-opens.md §2, §3, §6, spec/sync-store.md §4): the key actors
//! are given as proved, since who signed is sync's to check.

use super::*;

// §3, spec/permissions.md §1.7: a peer has the greatest of the least roles along the paths up from its key actor, on a
// thing and through actors at any depth, by the grants held here; and nothing once one of them ends.
#[test]
fn a_peer_is_served_by_the_walk_up_from_its_key() {
    let mut w = World::new(3);
    w.make(&["A", "B", "C", "t"]);
    w.given(&[("A", "#1", Read), ("B", "A", Write), ("t", "B", Admin), ("C", "#1", Write), ("t", "C", Sync)]);
    let role = |w: &World, on: &str, i: usize| w.nodes[0].engine.peer_role(&w.things[on], &w.proven(i));
    assert_eq!(["A", "B", "t", "C"].map(|on| role(&w, on, 1)), [Some(Read), Some(Read), Some(Read), Some(Write)]);
    assert_eq!(role(&w, "t", 2), None, "a stranger");
    let made = w.made_of("t") + w.made_of("B");
    w.revokes(0, "A", "#1");
    assert_eq!(["A", "B", "t"].map(|on| role(&w, on, 1)), [None, None, Some(Sync)], "refused two actors up, by the other way still sync");
    assert_eq!(w.made_of("t") + w.made_of("B"), made, "with no new key made");
    w.revokes(0, "C", "#1");
    assert_eq!(role(&w, "t", 1), None);
}

// §6 Telling, Taking it, Show: whom a revoke ended is shown that write alone and loses the role by it; one
// holding a newer grant shows that to a peer that knows the revoke alone, and is served again.
#[test]
fn an_ended_role_is_told_and_a_newer_one_shown() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Read);
    w.grants(0, "t", "#2", Admin);
    let t = w.things["t"];
    let one = w.proven(1);
    assert_eq!(w.nodes[0].engine.roles_ended(&t, &one), [].into(), "a role that stands");
    w.revokes(2, "t", "#1");
    let ended = w.nodes[2].engine.roles_ended(&t, &one);
    assert_eq!(ended.len(), 1, "it was revoked");
    assert_eq!(w.nodes[2].engine.roles_ended(&t, &w.proven(0)), [].into(), "one that never had a role by this");
    let shown = w.nodes[2].engine.shown(&ended).unwrap();
    let pass = w.nodes[1].engine.open_pass();
    w.nodes[1].engine.take_shown(&shown).unwrap();
    assert_eq!(w.nodes[1].engine.acting_role(&w.node(1), &t), None);
    w.nodes[1].engine.close_pass(pass).unwrap();

    // node 0 hears of the revoke and grants again; node 2 hears nothing of it
    w.note();
    w.sync(0);
    w.grants_with(0, "t", "#1", Read, History::All);
    let again = w.nodes[0].engine.role_given_by(&t);
    assert!(again.is_empty(), "by its record grant");
    w.note();
    w.sync(1);
    assert_eq!(w.nodes[2].engine.peer_role(&t, &one), None);
    let given = w.nodes[1].engine.role_given_by(&t);
    let shown = w.nodes[1].engine.shown(&given).unwrap();
    let pass = w.nodes[2].engine.open_pass();
    w.nodes[2].engine.take_shown(&shown).unwrap();
    assert_eq!(w.nodes[2].engine.peer_role(&t, &one), Some(Read), "shown the newer grant");
    w.nodes[2].engine.close_pass(pass).unwrap();
}

// promise: holding-deletes-nothing, store-verifies, only-writers-add
// spec/sync-store.md §4 Judged: whoever holds or reads the thing, or only claims a writer's path, has no stamp and no
// delete taken at a store; nor has a writer's stamp of another entry, wrap or unit, or one another key made.
#[test]
fn a_store_takes_content_and_deletes_of_writers_alone() {
    use osis_blob::{Along, Stamp, Wrap};
    let mut w = World::new(6);
    w.make(&["A", "t"]);
    w.given(&[("A", "#1", Write), ("t", "A", Write), ("t", "#2", Read), ("t", "#3", Sync)]);
    w.sync(5);
    w.tell();
    let (t, store) = (w.things["t"], &w.nodes[3].engine);
    let u = osis_blob::Unit::kept(t);
    let signs_as = |i: usize| w.nodes[i].engine.signs_as(&t);
    let writer = signs_as(1).expect("a writer through A");
    let secret = |i: usize| w.nodes[i].engine.identity().actor().sign().clone();
    let (b, wrap) = (osis_base::BlobId([7; 32]), Wrap::Sealed([1; osis_crypto::WRAP_LEN]));
    let takes = |by: &Along, key: &osis_crypto::SigningSecret| store.stamp_taken(&u, &b, &wrap, &Stamp::sign(key, std::sync::Arc::new(by.clone()), &u.name(), &b, &wrap, &mut osis_crypto::SeededRng::from_u64(0)).unwrap());
    assert!(takes(&writer.by, &writer.key) && store.deletes(&t, &writer.by, Some(&writer.by)));
    for i in [2, 3, 4] {
        assert!(signs_as(i).is_none(), "node {i} signs nothing itself");
        let direct = Along { author: w.node(i), key: None, path: osis_commit::Path { things: vec![], ..writer.by.path.clone() } };
        for by in [Along { author: w.node(i), key: None, path: writer.by.path.clone() }, direct] {
            assert!(!takes(&by, &secret(i)), "node {i} stamps as {by:?}");
            assert!(!store.deletes(&t, &by, Some(&writer.by)) && !store.deletes(&t, &by, None), "node {i} deletes as {by:?}");
        }
        assert!(!takes(&writer.by, &secret(i)), "node {i} signs in the writer's name");
    }
    let good = Stamp::sign(&writer.key, writer.by.clone(), &u.name(), &b, &wrap, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
    assert!(!store.stamp_taken(&u, &osis_base::BlobId([8; 32]), &wrap, &good), "another entry");
    assert!(!store.stamp_taken(&u, &b, &Wrap::Sealed([2; osis_crypto::WRAP_LEN]), &good), "another wrap");
    assert!(!store.stamp_taken(&osis_blob::Unit::thing(t), &b, &wrap, &good), "another unit");
}

// spec/sync-store.md §4 Judged, Properties (a revoked writer stops): a stamp and a delete are judged by the
// grants held now, at any depth of the path.
#[test]
fn a_revoked_writer_stamps_nothing() {
    let mut w = World::new(4);
    w.make(&["A", "t"]);
    w.given(&[("A", "#1", Write), ("t", "A", Write), ("t", "#2", Read), ("t", "#3", Sync)]);
    w.tell();
    let t = w.things["t"];
    let by = |w: &World, i: usize| w.nodes[i].engine.signs_as(&t).map(|s| s.by);
    assert!(by(&w, 2).is_none() && by(&w, 3).is_none(), "no writer");
    let one = by(&w, 1).expect("a writer through A");
    let store = |w: &World| (w.nodes[3].engine.stamps(&t, &one), w.nodes[3].engine.deletes(&t, &one, Some(&one)));
    assert_eq!(store(&w), (true, true));
    w.revokes(0, "A", "#1");
    w.tell();
    assert_eq!(store(&w), (false, false));
}

// spec/sync-store.md §3 Readings, §4 Judged: a store under a fork takes what either side's writers stamp, and
// no side deletes there what a writer of the other alone stamped.
#[test]
fn a_side_deletes_only_what_its_writers_stamped() {
    let mut w = World::new(5);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Write), ("t", "#3", Write), ("t", "#4", Sync)]);
    let t = w.things["t"];
    // two admins revoke each other's writer and each other, neither knowing of the other's
    for (by, other, writer) in [(0, "#1", "#3"), (1, "#0", "#2")] {
        w.revokes(by, "t", writer);
        w.revokes(by, "t", other);
    }
    let by: Vec<_> = (0..4).map(|i| w.nodes[i].engine.signs_as(&t).map(|s| s.by)).collect();
    w.note();
    w.sync(4);
    let (zero, one) = (by[0].clone().expect("an admin"), by[1].clone().expect("an admin"));
    let e = &w.nodes[4].engine;
    assert!(e.stamps(&t, &zero) && e.stamps(&t, &one), "each holds on its side");
    assert!(e.deletes(&t, &zero, Some(&zero)) && e.deletes(&t, &one, Some(&one)));
    assert!(!e.deletes(&t, &zero, Some(&one)) && !e.deletes(&t, &one, Some(&zero)), "the other side's");
}

// spec/sync-store.md §3 Readings: a store serves whoever may have a role on some side, by a way whole on that side. So one
// out of an actor on one side, whose actor is off the thing on the other, is not served, though a side has each grant.
#[test]
fn a_store_serves_by_ways_whole_on_a_side() {
    let mut w = World::new(4);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("t", "M", Admin), ("t", "#3", Sync)]);
    // by name alone, for a store that was told of it
    w.tell();
    let t = w.things["t"];
    let role = |w: &World, i: usize| w.nodes[3].engine.peer_role(&t, &w.proven(i));
    assert_eq!(role(&w, 1), Some(Admin));
    w.revokes(0, "M", "#1");
    w.revokes(1, "M", "#0");
    w.revokes(1, "t", "M");
    w.note();
    w.sync(3);
    let e = &w.nodes[3].engine;
    assert_eq!((role(&w, 0), role(&w, 1)), (Some(Admin), None));
    let m = w.things["M"];
    assert_eq!(e.peer_role(&m, &w.proven(1)), Some(Admin), "on its own side it is in the actor");
    assert!(e.may_have(&t, &w.actor("M"), Admin), "and the actor on the thing on the other");
    // what sync matches says the same
    let (actors, served) = (e.peer_actors(&w.proven(1)), e.served(&t));
    assert_eq!(actors.iter().filter_map(|(a, most)| served.get(a).map(|r| *r.min(most))).max(), None);
}

// spec/validity.md §5.3: Alice and node 1 revoke each other; she lets node 3 in and out again. No side has it, so no store serves
// it, takes its stamp, or keeps it a role at its own node. One in from before whom one side revoked is served.
#[test]
fn whom_one_side_let_in_and_out_no_store_serves() {
    let mut w = World::new(5);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Sync), ("t", "#4", Read)]);
    let t = w.things["t"];
    w.revokes(0, "t", "#1");
    w.revokes(1, "t", "#0");
    w.grants(0, "t", "#3", Write);
    w.revokes(0, "t", "#3");
    w.revokes(0, "t", "#4");
    w.note();
    w.sync(2);
    let role = |i: usize| w.nodes[2].engine.peer_role(&t, &w.proven(i));
    assert_eq!([0, 1, 3, 4].map(role), [Some(Admin), Some(Admin), None, Some(Read)]);
}

// spec/sync-opens.md §3: a node that reads a thing serves it by its own reading alone, whatever role another side gives
// a peer on an actor it keeps in a blind store.
#[test]
fn a_reader_serves_by_its_own_side_what_an_actor_it_keeps_reads() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Sync), ("t", "M", Read), ("t", "#2", Read)]);
    let t = w.things["t"];
    w.revokes(0, "M", "#1");
    w.note();
    w.sync(2);
    w.revokes(1, "M", "#0");
    w.note();
    w.sync(2);
    let e = &w.nodes[2].engine;
    assert!(!e.grants(&w.things["M"]).contains_key(&w.actor("#1")), "by node 2's reading it is out");
    let p = w.proven(1);
    assert_eq!(e.peer_role(&t, &p), None);
    let (actors, served) = (e.peer_actors(&p), e.served(&t));
    let role = actors.iter().filter_map(|(a, most)| served.get(a).map(|r| *r.min(most))).max();
    assert_eq!(role, None, "{actors:?} {served:?}");
}

// spec/sync-judgement.md §2 Permissions units, spec/history.md §11: a node with a destroyed actor's permissions unit
// alone judges it closed, so it reads nothing by it and nothing is sealed to it.
#[test]
fn a_permissions_unit_tells_of_a_destruction() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.given(&[("M", "#2", Read), ("t", "M", Read), ("t", "#1", Write)]);
    let (m, t) = (w.things["M"], w.things["t"]);
    assert!(w.nodes[1].engine.syncs_permissions(&m) && !w.nodes[1].engine.closure_holds(&m));
    let role = |w: &World| w.nodes[1].engine.peer_role(&t, &w.proven(2));
    assert_eq!(role(&w), Some(Read));
    w.nodes[0].engine.destroy(&m).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.tell();
    assert_eq!(role(&w), None);
    let c = w.writes(1, "t", "after").unwrap();
    w.tell();
    assert!(!w.hears(2, &c));
}

// §6 Show: what gives a node its role on a thing is of that thing alone.
#[test]
fn what_gives_a_role_shows_no_actor_granted_beside_it() {
    let mut w = World::new(2);
    w.make(&["M", "u"]);
    w.given(&[("M", "#1", Write), ("u", "#1", Read), ("u", "M", Sync)]);
    let (m, u) = (w.things["M"], w.things["u"]);
    let e = &mut w.nodes[1].engine;
    let given = e.role_given_by(&u);
    assert!(!given.is_empty());
    let shown = e.shown(&given).unwrap();
    let on = |v: &osis_base::Value| osis_commit::CommitBlob::decode(&osis_base::encode(v)).unwrap().header.things();
    assert!(shown.commits.iter().all(|c| !on(c).contains(&m)), "M's role commits");
    assert!(shown.records.iter().all(|r| r.tid() != m), "M's record");
}

// §3: a node that reads a thing answers by its own reading of the actors it reaches. A member of the other side of an
// actor's fork is served nothing the actor reads.
#[test]
fn a_reader_serves_no_member_of_the_other_side() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("t", "M", Write), ("t", "#2", Read)]);
    let (m, t) = (w.things["M"], w.things["t"]);
    w.revokes(0, "M", "#1");
    w.note();
    w.sync(2);
    w.revokes(1, "M", "#0");
    w.note();
    w.sync(2);
    let e = &w.nodes[2].engine;
    assert!(!e.forks_held().is_empty() || e.syncs_permissions(&m));
    assert!(!e.grants(&m).contains_key(&w.actor("#1")), "by node 2's reading it is out");
    assert_eq!(e.peer_role(&t, &w.proven(1)), None);
}

// §6 Telling: whose grant fell with what its author had is told the write that took that, be it a revoke its
// author had not heard of, or one it was made before that does not list it.
#[test]
fn a_grant_that_fell_with_its_author_is_told() {
    for apart in [false, true] {
        let mut w = World::new(4);
        w.make(&["t"]);
        w.given(&[("t", "#1", Admin), ("t", "#2", Sync)]);
        let t = w.things["t"];
        // one admin grants; the other, hearing nothing of it, revokes that admin
        if apart {
            w.grants_with(1, "t", "#3", Read, History::All);
            w.revokes(0, "t", "#1");
        } else {
            w.revokes(0, "t", "#1");
            w.grants_with(1, "t", "#3", Read, History::All);
        }
        w.note();
        w.sync(2);
        let p = w.proven(3);
        let e = &w.nodes[2].engine;
        assert_eq!(e.peer_role(&t, &p), None);
        let told = e.roles_ended(&t, &p);
        let revoke = w.nodes[0].engine.roles_ended(&t, &w.proven(1));
        let shown = w.nodes[2].engine.shown(&told).unwrap();
        assert_eq!((told.len(), told), (1, revoke), "apart: {apart}");
        // nor is it shown the grant that fell, where the revoke's author had not heard of it
        let ids: Vec<_> = shown.commits.iter().map(|v| osis_commit::CommitBlob::decode(&osis_base::encode(v)).unwrap()).filter(|b| b.header.author == w.node(1) && b.header.aspects[0].tid == t).collect();
        assert!(ids.is_empty(), "apart: {apart}");
    }
}

// spec/sync-store.md §4 Judged: forks, however many, hold up no delete of one whose own path none of them touches.
#[test]
fn a_store_takes_a_delete_no_fork_touches() {
    let mut w = World::new(5);
    let actors = ["A", "B", "C", "D", "E", "F", "G"];
    w.make(&[&actors[..], &["t"]].concat());
    let on_t = actors.iter().map(|m| ("t", *m, Read)).chain([("t", "#2", Write), ("t", "#3", Write), ("t", "#4", Sync)]);
    w.given(&actors.iter().map(|m| (*m, "#1", Admin)).chain(on_t).collect::<Vec<_>>());
    for m in &actors {
        w.revokes(0, m, "#1");
        w.revokes(1, m, "#0");
    }
    let by: Vec<_> = [2, 3].map(|i| w.nodes[i].engine.signs_as(&w.things["t"]).expect("a writer").by).into();
    w.note();
    w.sync(4);
    let (t, e) = (w.things["t"], &w.nodes[4].engine);
    assert!(e.unsettled(), "the store holds the forks");
    assert!(e.stamps(&t, &by[0]) && e.deletes(&t, &by[0], Some(&by[0])) && e.deletes(&t, &by[0], Some(&by[1])));
}
