//! What the roster says between two nodes (spec/sync-opens.md §2, §3, §6, spec/sync-store.md §4): the proofs
//! are given as judged, since who signed them is sync's to check.

use super::*;
use osis_crypto::{KeyProof, SeededRng};

impl World {
    /// Node `i` signs a stamp on an entry of `on`: it bears it, and every other node holding `on` is shown it by a
    /// source, as sync's rows would have it (spec/sync-judgement.md §2 Evidence).
    pub(super) fn will_sign(&mut self, i: usize, on: &str) {
        let t = self.things[on];
        let by = self.nodes[i].engine.signs_as(&t).unwrap().by;
        self.nodes[i].engine.set_stamped(&t, std::slice::from_ref(&by)).unwrap();
        self.tell();
        let holders: Vec<usize> = (0..self.nodes.len()).filter(|n| *n != i && self.nodes[*n].engine.closure_holds(&t)).collect();
        for n in holders {
            self.nodes[n].engine.set_stamped(&t, std::slice::from_ref(&by)).unwrap();
        }
        self.tell();
    }

    /// What node `i` proves: its key, claiming its node thing then `path`, and by key `keyed`.
    fn proves(&self, i: usize, path: &[&str], keyed: &[&str]) -> Presented {
        let tid = |n: &&str| self.actor(n).thing().unwrap();
        let claims = std::iter::once(self.node(i)).chain(path.iter().map(tid)).collect();
        let key = self.nodes[i].engine.identity().actor().id();
        let mut p = Presented::default();
        p.sign(key, claims);
        for n in keyed {
            p.answer(tid(n), self.mark(i, tid(n)));
        }
        p
    }

    /// The mark of the current keys of `m` as node `i` reads them.
    fn mark(&self, i: usize, m: Tid) -> [u8; 32] {
        osis_engine::sync::key_mark(self.nodes[i].engine.challenge_keys(&m).into_iter().next().into_iter().flatten().map(|k| k.0))
    }

    /// Whether node `i` answers a challenge of node `by` on actor `name`.
    fn answers(&self, by: usize, i: usize, name: &str) -> bool {
        let m = self.things[name];
        let on = KeyProof { by_listener: true, actor: &m, dialer_challenge: &[1; 32], listener_challenge: &[2; 32], listener_key: &[3; 32] };
        let mut rng = SeededRng::from_u64(3);
        let sets = self.nodes[by].engine.challenge_keys(&m);
        assert!(!sets.is_empty(), "nothing to ask");
        let (sent, want): (Vec<_>, Vec<_>) = sets.iter().map(|s| on.challenge(&s.iter().map(|(k, p)| (*k, p)).collect::<Vec<_>>(), &mut rng).unwrap()).unzip();
        self.nodes[i].engine.answer_challenge(&m, &on, &sent).is_some_and(|(n, mac)| osis_crypto::answers(&want[n as usize], &mac))
    }
}

// §2 Signed proof, §3: who proves an actor counts as each actor whose roster gives that one read, until the
// roster gives it no more; a path proves the thing it ends at only along grants giving sync.
#[test]
fn a_signature_goes_no_further_than_sync() {
    let mut w = World::new(3);
    w.make(&["A", "B", "t"]);
    w.given(&[("A", "#1", Read), ("B", "#1", Sync), ("t", "A", Write), ("t", "B", Write)]);
    let t = w.things["t"];
    let role = |p: Presented| w.nodes[0].engine.peer_role(&t, &p);
    assert_eq!(role(w.proves(1, &[], &[])), Some(Write), "its key actor reads its node thing, which reads A");
    assert_eq!(role(w.proves(2, &["A"], &["#2"])), None, "a path no grant joins");
    w.removes(0, "A", "#1");
    let t = w.things["t"];
    let role = |p: Presented| w.nodes[0].engine.peer_role(&t, &p);
    assert_eq!(role(w.proves(1, &["A"], &["#1"])), None, "removed");
    assert_eq!(role(w.proves(1, &["B"], &[])), Some(Sync), "at most sync, whatever B holds");
    assert_eq!(role(w.proves(2, &["B"], &["#2"])), None, "a path no grant joins");
}

// §2 Signed proof: a grant above sync proves nothing on a path, so one with sync on a reader of C is nobody on what C
// has a role on: C's readers prove it by its key, which that one never had, and a reader removed would pass so too.
#[test]
fn a_signed_path_ends_before_a_grant_above_sync() {
    let mut w = World::new(2);
    w.make(&["B", "C", "t"]);
    w.given(&[("B", "#1", Sync), ("C", "B", Read), ("t", "C", Write)]);
    let role = |on: &str, path: &[&str]| w.nodes[0].engine.peer_role(&w.things[on], &w.proves(1, path, &[]));
    assert_eq!(role("C", &["B"]), Some(Sync), "by a grant of sync");
    assert_eq!(role("t", &["B", "C"]), None);
}

// §2 Key proof: once a removal's key is held by the peer, the removed party answers no challenge on it, and a
// member that has not heard of the key is out of date, not locked out: it answers whoever is behind as it is.
#[test]
fn a_removed_reader_answers_no_challenge() {
    let mut w = World::new(4);
    w.make(&["A"]);
    for to in ["#1", "#2"] {
        w.grants(0, "A", to, Read);
    }
    assert!(w.answers(0, 1, "A") && w.answers(0, 2, "A"));
    assert!(!w.answers(0, 3, "A"), "a stranger");
    w.removes(0, "A", "#1");
    assert!(!w.answers(0, 1, "A") && !w.answers(0, 2, "A"), "nobody else holds the new key yet");
    assert!(w.answers(1, 2, "A"), "behind together");
    w.tell();
    assert!(w.answers(0, 2, "A") && !w.answers(0, 1, "A"));
}

// §2 Challenge: every current key of a side is asked for, not one. A removal and a rotation made beside it
// leave two: the party removed opens the one whose rotator had not heard, and that is not enough.
#[test]
fn a_challenge_asks_for_every_current_key() {
    let mut w = World::new(5);
    w.make(&["A"]);
    for (to, role) in [("#1", Read), ("#2", Read), ("#3", Admin), ("#4", Read)] {
        w.grants(0, "A", to, role);
    }
    let a = w.things["A"];
    let all = ["#0", "#1", "#2", "#3", "#4"].map(|n| w.actor(n));
    w.nodes[3].engine.rotate_boxing_only(&a, &all).unwrap();
    w.note();
    w.sync(1);
    // node 0 has not heard of that key
    w.removes(0, "A", "#1");
    w.note();
    for i in [2, 4] {
        w.sync(i);
    }
    let asked = w.nodes[2].engine.challenge_keys(&a);
    assert_eq!(asked.iter().map(Vec::len).collect::<Vec<_>>(), [2], "one side, two keys");
    assert_eq!(asked[0].iter().filter(|(k, _)| w.nodes[1].engine.opens(&a, k)).count(), 1, "the one removed opens one");
    assert!(w.answers(2, 4, "A"));
    assert!(!w.answers(2, 1, "A"));
}

// §6 Telling, Taking it, Show: whom a removal ended is shown that write alone and loses the role by it; one
// holding a newer grant shows that to a peer that knows the removal alone, and is served again.
#[test]
fn an_ended_role_is_told_and_a_newer_one_shown() {
    let mut w = World::new(3);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Read);
    w.grants(0, "t", "#2", Admin);
    let t = w.things["t"];
    let one = w.proves(1, &[], &["#1"]);
    assert_eq!(w.nodes[0].engine.roles_ended(&t, &one), [].into(), "a role that stands");
    w.removes(2, "t", "#1");
    let (on, ended) = *w.nodes[2].engine.roles_ended(&t, &one).first().expect("it was removed");
    assert_eq!(on, t);
    assert_eq!(w.nodes[2].engine.roles_ended(&t, &w.proves(0, &[], &[])), [].into(), "one that never had a role by this");
    let shown = w.nodes[2].engine.shown(Some(&t), &[ended].into(), &BTreeSet::new()).unwrap();
    let pass = w.nodes[1].engine.open_pass();
    w.nodes[1].engine.take_shown(&shown, None).unwrap();
    assert_eq!(w.nodes[1].engine.acting_role(&w.node(1), &t), None);
    w.nodes[1].engine.close_pass(pass).unwrap();

    // node 0 hears of the removal and grants again; node 2 hears nothing of it
    w.note();
    w.sync(0);
    w.grants_with(0, "t", "#1", Read, History::All);
    let again = w.nodes[0].engine.role_given_by(&t);
    assert!(again.0.is_empty() || !w.nodes[0].engine.shown(Some(&t), &again.0, &again.1).unwrap().is_empty());
    w.note();
    w.sync(1);
    assert_eq!(w.nodes[2].engine.peer_role(&t, &one), None);
    let given = w.nodes[1].engine.role_given_by(&t);
    let shown = w.nodes[1].engine.shown(Some(&t), &given.0, &given.1).unwrap();
    let pass = w.nodes[2].engine.open_pass();
    w.nodes[2].engine.take_shown(&shown, None).unwrap();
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
    w.will_sign(1, "t");
    let (t, store) = (w.things["t"], &w.nodes[3].engine);
    let u = osis_blob::Unit::kept(t);
    let signs_as = |i: usize| w.nodes[i].engine.signs_as(&t);
    let writer = signs_as(1).expect("a writer through A");
    let secret = |i: usize| w.nodes[i].engine.identity().actor().sign().clone();
    let (b, wrap) = (osis_base::BlobId([7; 32]), Wrap::Sealed([1; osis_crypto::WRAP_LEN]));
    let takes = |by: &Along, key: &osis_crypto::SigningSecret| store.stamp_taken(&u, &b, &wrap, &Stamp::sign(key, std::sync::Arc::new(by.clone()), &u.name(), &b, &wrap));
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
    let good = Stamp::sign(&writer.key, writer.by.clone(), &u.name(), &b, &wrap);
    assert!(!store.stamp_taken(&u, &osis_base::BlobId([8; 32]), &wrap, &good), "another entry");
    assert!(!store.stamp_taken(&u, &b, &Wrap::Sealed([2; osis_crypto::WRAP_LEN]), &good), "another wrap");
    assert!(!store.stamp_taken(&osis_blob::Unit::thing(t), &b, &wrap, &good), "another unit");
}

// spec/sync-store.md §4 Judged, Properties (a removed writer stops): a stamp and a delete are judged by the
// roster held now, at any depth of the path.
#[test]
fn a_removed_writer_stamps_nothing() {
    let mut w = World::new(4);
    w.make(&["A", "t"]);
    w.given(&[("A", "#1", Write), ("t", "A", Write), ("t", "#2", Read), ("t", "#3", Sync)]);
    w.will_sign(1, "t");
    let t = w.things["t"];
    let by = |w: &World, i: usize| w.nodes[i].engine.signs_as(&t).map(|s| s.by);
    assert!(by(&w, 2).is_none() && by(&w, 3).is_none(), "no writer");
    let one = by(&w, 1).expect("a writer through A");
    let store = |w: &World| (w.nodes[3].engine.stamps(&t, &one), w.nodes[3].engine.deletes(&t, &one, Some(&one)));
    assert_eq!(store(&w), (true, true));
    w.removes(0, "A", "#1");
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
    // two admins remove each other's writer and each other, neither knowing of the other's
    for (by, other, writer) in [(0, "#1", "#3"), (1, "#0", "#2")] {
        w.removes(by, "t", writer);
        w.removes(by, "t", other);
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

// spec/sync-store.md §3 Readings: a role is asked of each side by itself. One that a side keeps on an actor, and
// the other side keeps that actor on the thing, has a role on the thing on neither, and is served nothing.
#[test]
fn a_role_joins_no_two_sides() {
    let mut w = World::new(4);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("t", "M", Admin), ("t", "#3", Sync)]);
    // by name alone, for a store that was told of it
    w.will_sign(1, "t");
    let t = w.things["t"];
    let role = |w: &World, i: usize| w.nodes[3].engine.peer_role(&t, &w.proves(i, &[], &[if i == 0 { "#0" } else { "#1" }]));
    assert_eq!(role(&w, 1), Some(Admin));
    w.removes(0, "M", "#1");
    w.removes(1, "M", "#0");
    w.removes(1, "t", "M");
    w.note();
    w.sync(3);
    assert!(!w.nodes[3].engine.forks(usize::MAX).0.is_empty(), "the store holds the fork");
    assert!(role(&w, 0).is_some(), "node 0 made the thing");
    assert_eq!(role(&w, 1), None, "out of the actor on one side, the actor off the thing on the other");
    w.tell();
}

// spec/sync-opens.md §3: a node that reads a thing serves it by its own reading alone, whatever role another side gives
// a peer on an actor it keeps in a blind store.
#[test]
fn a_reader_serves_by_its_own_side_what_an_actor_it_keeps_reads() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("M", "#2", Sync), ("t", "M", Read), ("t", "#2", Read)]);
    let t = w.things["t"];
    w.removes(0, "M", "#1");
    w.note();
    w.sync(2);
    w.removes(1, "M", "#0");
    w.note();
    w.sync(2);
    let e = &w.nodes[2].engine;
    assert!(!e.roster(&w.things["M"]).contains_key(&w.actor("#1")), "by node 2's reading it is out");
    let p = w.proves(1, &[], &["M", "#1"]);
    assert_eq!(e.peer_role(&t, &p), None);
    let (actors, served) = (e.peer_actors(&p), e.served(&t));
    let role = actors.iter().filter_map(|(a, most)| served.get(a).map(|r| *r.min(most))).max();
    assert_eq!(role, None, "{actors:?} {served:?}");
}

// spec/sync-judgement.md §2 The log, spec/history.md §11: a follower of a destroyed actor's log judges it
// destroyed, by its witness's header and the request's, so challenges nobody on it and seals nothing to it.
#[test]
fn a_follower_learns_of_a_destruction() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.grants(0, "t", "M", Read);
    w.grants(0, "t", "#1", Write);
    let m = w.things["M"];
    let asks = |w: &World| !w.nodes[1].engine.challenge_keys(&m).is_empty();
    assert!(w.nodes[1].engine.follows_log(&m) && !w.nodes[1].engine.closure_holds(&m) && asks(&w));
    let mut d = Mutation::new();
    d.purge(osis_commit::PurgeItem::Aspect { tid: m, ak: osis_base::Ak::new("created.0").unwrap() });
    w.nodes[0].engine.commit(d).unwrap();
    w.nodes.iter().for_each(|p| p.clock.advance(1_000));
    w.tell();
    assert!(!asks(&w), "still an actor to its follower");
}

// §6 Show, spec/sync-judgement.md §2 Logs: what gives a node its role on a thing is shown of no actor whose log it may
// not name for that thing: a grant another made of the thing to an actor it reads shows nothing of the actor.
#[test]
fn what_gives_a_role_shows_no_actor_granted_beside_it() {
    let mut w = World::new(2);
    w.make(&["M", "u"]);
    w.given(&[("M", "#1", Write), ("u", "#1", Read), ("u", "M", Sync)]);
    let (m, u) = (w.things["M"], w.things["u"]);
    let e = &mut w.nodes[1].engine;
    let given = e.role_given_by(&u);
    assert!(!given.0.is_empty());
    let shown = e.shown(Some(&u), &given.0, &given.1).unwrap();
    let on = |v: &osis_base::Value| osis_commit::CommitBlob::decode(&osis_base::encode(v)).unwrap().header.things();
    assert!(shown.commits.iter().all(|c| !on(c).contains(&m)), "M's role commits");
    assert!(shown.records.iter().all(|r| r.tid() != m), "M's record");
}

// §2 Challenge, §3: a node that reads a thing answers by its own reading of the actors it follows. A member of the
// other side of an actor's fork shows that side's keys, and is served nothing the actor reads.
#[test]
fn a_reader_serves_no_member_of_the_other_side() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    w.given(&[("M", "#1", Admin), ("t", "M", Write), ("t", "#2", Read)]);
    let (m, t) = (w.things["M"], w.things["t"]);
    w.removes(0, "M", "#1");
    w.note();
    w.sync(2);
    w.removes(1, "M", "#0");
    w.note();
    w.sync(2);
    let e = &w.nodes[2].engine;
    assert!(!e.forks(usize::MAX).0.is_empty() || e.follows_log(&m));
    assert!(!e.roster(&m).contains_key(&w.actor("#1")), "by node 2's reading it is out");
    assert!(e.challenge_keys(&m).len() > 1, "both sides are asked for");
    assert!(w.answers(2, 1, "M"), "it opens its own side's");
    assert_eq!(e.peer_role(&t, &w.proves(1, &[], &["M"])), None);
}

// spec/sync-opens.md §6 Telling: what a peer claims and does not prove ends no role of its: a stranger naming a
// thing and an actor that had a role there is told nothing.
#[test]
fn a_claimed_path_is_told_no_end() {
    let mut w = World::new(3);
    w.make(&["A", "t"]);
    w.given(&[("A", "#1", Read), ("t", "A", Write)]);
    w.removes(0, "t", "A");
    let t = w.things["t"];
    let told = |p: Presented| w.nodes[0].engine.roles_ended(&t, &p).len();
    assert_eq!(told(w.proves(1, &[], &["A"])), 1, "a reader of A");
    assert_eq!(told(w.proves(2, &["A"], &[])), 0, "a stranger that only names A");
}

// §6 Telling: whose grant fell with what its author had is told the write that took that, be it a removal its
// author had not heard of, or one it was made before that does not list it.
#[test]
fn a_grant_that_fell_with_its_author_is_told() {
    for apart in [false, true] {
        let mut w = World::new(4);
        w.make(&["t"]);
        w.given(&[("t", "#1", Admin), ("t", "#2", Sync)]);
        let t = w.things["t"];
        // one admin grants; the other, hearing nothing of it, removes that admin
        if apart {
            w.grants_with(1, "t", "#3", Read, History::All);
            w.removes(0, "t", "#1");
        } else {
            w.removes(0, "t", "#1");
            w.grants_with(1, "t", "#3", Read, History::All);
        }
        w.note();
        w.sync(2);
        let p = w.proves(3, &[], &[]);
        let e = &w.nodes[2].engine;
        assert_eq!(e.peer_role(&t, &p), None);
        let told = e.roles_ended(&t, &p);
        let removal = w.nodes[0].engine.roles_ended(&t, &w.proves(1, &[], &[]));
        assert_eq!((told.len(), told), (1, removal), "apart: {apart}");
    }
}

// §6 Telling: a store whose sync came through an actor is told the write that took it off that actor.
#[test]
fn a_store_removed_from_an_actor_is_told() {
    let mut w = World::new(3);
    w.make(&["A", "t"]);
    w.given(&[("A", "#1", Sync), ("t", "A", Sync)]);
    let (a, t) = (w.things["A"], w.things["t"]);
    assert_eq!(w.nodes[0].engine.peer_role(&t, &w.proves(1, &["A"], &[])), Some(Sync));
    w.removes(0, "A", "#1");
    let told: Vec<_> = w.nodes[0].engine.roles_ended(&t, &w.proves(1, &["A"], &[])).into_iter().map(|x| x.0).collect();
    assert_eq!(told, [a]);
    assert!(w.nodes[0].engine.roles_ended(&t, &w.proves(2, &["A"], &[])).is_empty(), "a stranger");
}

// spec/sync-store.md §3 Readings, §4 Judged: a store holding more forks than it tries sides of takes of two writers
// no fork names no delete of what the other stamped, as a side it did not try may have removed the one alone; each still
// deletes its own.
#[test]
fn a_store_that_tried_not_every_side_takes_no_delete_for_them() {
    let actors = ["A", "B", "C", "D", "E", "F", "G"];
    for (n, takes) in [(6, true), (7, false)] {
        let mut w = World::new(5);
        w.make(&[&actors[..n], &["t"]].concat());
        let on_t = actors[..n].iter().map(|m| ("t", *m, Read)).chain([("t", "#2", Write), ("t", "#3", Write), ("t", "#4", Sync)]);
        w.given(&actors[..n].iter().map(|m| (*m, "#1", Admin)).chain(on_t).collect::<Vec<_>>());
        for m in &actors[..n] {
            w.removes(0, m, "#1");
            w.removes(1, m, "#0");
        }
        let by: Vec<_> = [2, 3].map(|i| w.nodes[i].engine.signs_as(&w.things["t"]).expect("a writer").by).into();
        w.note();
        w.sync(4);
        let (t, e) = (w.things["t"], &w.nodes[4].engine);
        assert_eq!(e.forks(usize::MAX).0.len(), n);
        assert!(e.stamps(&t, &by[0]) && e.deletes(&t, &by[0], Some(&by[0])), "{n} forks: its own");
        assert_eq!(e.deletes(&t, &by[0], Some(&by[1])), takes, "{n} forks: another's");
    }
}

// spec/permissions.md §1.7, spec/sync-opens.md §2 Signed proof: sync on an actor is sync on what the actor has a role on, whether or not
// its grant may be granted on; and no more once it is removed.
#[test]
fn sync_that_may_grant_goes_along_a_signed_path() {
    let mut w = World::new(2);
    w.make(&["A", "t"]);
    w.given(&[("t", "A", Write)]);
    let (a, t) = (w.things["A"], w.things["t"]);
    let who = w.actor("#1");
    let pass = w.nodes[0].engine.open_pass();
    w.show(0, w.node(1));
    let g = osis_schema::core_types::Grant { may_grant: true, ..grant(Sync) };
    w.nodes[0].engine.grant_with(&a, who, &g, History::All).unwrap();
    w.nodes[0].engine.close_pass(pass).unwrap();
    let role = |w: &World| w.nodes[0].engine.peer_role(&t, &w.proves(1, &["A"], &[]));
    assert_eq!(role(&w), Some(Sync));
    w.removes(0, "A", "#1");
    assert_eq!(role(&w), None);
}

// §6 Taken, spec/sync-judgement.md §2 Evidence: a peer's own grant, shown for what it proved by signature, is held while
// the connection it was shown on is up, and goes with it: held for good, it would show the member to every holder.
#[test]
fn a_proofs_grant_goes_with_its_connection() {
    let mut w = World::new(3);
    w.make(&["M", "t"]);
    let (m, t) = (w.things["M"], w.things["t"]);
    w.nodes[2].engine.unhold(Strong(m)).unwrap();
    w.given(&[("M", "#1", Sync), ("t", "M", Sync), ("t", "#2", Read)]);
    let p = w.proves(1, &["M"], &[]);
    let one = w.actor("#1");
    let named = |w: &World| w.nodes[2].engine.core.ix.held.actors_of(&m).any(|a| *a == one);
    assert!(w.nodes[2].engine.follows_log(&m) && !w.nodes[2].engine.closure_holds(&m));
    assert!(!named(&w), "M's log shows nobody's grant");
    let given = w.nodes[1].engine.role_given_by(&t);
    assert!(given.1.contains(&(one, m)), "its own grant on a hop it signs");
    let shown = w.nodes[1].engine.shown(Some(&t), &given.0, &given.1).unwrap();
    w.nodes[2].engine.take_shown(&shown, Some((7, &p))).unwrap();
    assert!(named(&w), "while the connection is up");
    w.nodes[2].engine.shown_gone(7).unwrap();
    assert!(!named(&w), "gone with it");
}
