//! Whom a key is boxed for (spec/keys.md §3 Box names; spec/sync-judgement.md §2 Evidence, Logs): known to who holds
//! the thing, and to who follows it where it decides which of the thing's keys count.

use super::shown::{header_of, hides, team};
use super::*;
use osis_commit::{Opens, mark_secret};
use osis_schema::core_types::{BoxKey, Keys, Secrets};

impl World {
    /// Node `by` rotates `on` as a hostile writer: `lies` of what it made, at the new key.
    fn lies(&mut self, by: usize, on: &str, lies: impl FnOnce(&KeyId, &mut Keys, &mut Secrets)) -> KeyId {
        let t = self.things[on];
        self.ears.log.hostile.insert(self.node(by));
        let k = self.nodes[by].engine.rotate_lying(&t, lies).unwrap();
        self.nodes.iter().for_each(|p| p.clock.advance(1_000));
        let before = self.made.len();
        self.note();
        // as it sent it: it reads its own lie, and what it made goes as spent
        for p in &mut self.made[before..] {
            if let Some(bytes) = self.nodes[by].engine.take_forged(&p.id) {
                self.ears.made(&CommitBlob::decode(&bytes).unwrap());
                p.bytes = bytes;
            }
        }
        k
    }

    /// The commit as made of key `k` of `on`, whole.
    fn made_with(&self, on: &str, k: &KeyId) -> Package {
        let t = self.things[on];
        let made = |p: &&Package| {
            let b = CommitBlob::decode(&p.bytes).unwrap();
            let ai = b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0" && a.tid == t);
            ai.and_then(|ai| part(&b, ai)).is_some_and(|v| ct::KEYS.decode(&v).unwrap().records.contains_key(k))
        };
        self.made.iter().find(made).expect("made whole").clone()
    }

    /// Each of `to` is given key `k` of `on` as it was made, whole.
    fn hands(&mut self, on: &str, k: &KeyId, to: &[usize]) {
        let p = self.made_with(on, k);
        for i in to {
            let _ = self.serves(*i, &p);
            assert!(self.nodes[*i].engine.holds_commit(&p.id) || self.nodes[*i].engine.pends(&p.id), "node {i}");
        }
    }

    /// What names the boxes of `who` on `on`.
    fn naming(&self, on: &str, who: &str) -> osis_keys::BoxSecret {
        osis_keys::BoxSecret::of(&self.nodes[0].engine.grant_secrets(&self.things[on], &self.actor(who))[0])
    }

    /// Whether anything node `i` holds has `what` in its bytes.
    fn holds_bytes(&mut self, i: usize, what: &[u8]) -> bool {
        let ids = self.nodes[i].engine.commit_ids();
        ids.iter().any(|c| self.nodes[i].engine.package(c).unwrap().is_some_and(|p| p.bytes.windows(what.len()).any(|x| x == what)))
    }

    /// How many keys of `on` were made.
    fn made_of(&self, on: &str) -> usize {
        self.keys_made(on).len()
    }

    /// Each key of `on` made, with the part that made it.
    fn keys_made(&self, on: &str) -> Vec<(KeyId, Keys)> {
        self.keys_parts(on).into_iter().filter_map(|k| Some((*k.records.keys().next()?, k))).collect()
    }

    fn keys_parts(&self, on: &str) -> Vec<Keys> {
        let t = self.things[on];
        let parts = self.made.iter().map(|p| CommitBlob::decode(&p.bytes).unwrap()).filter(|b| b.header.aspects[0].tid == t);
        parts.filter_map(|b| part(&b, b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0")?)).map(|v| ct::KEYS.decode(&v).unwrap()).collect()
    }

    /// Who holds M and who follows it hold the same current keys of it.
    fn alike(&self, on: &str, holder: usize, followers: &[usize], at: &str) {
        for i in followers {
            assert!(!self.nodes[*i].engine.closure_holds(&self.things[on]));
            assert_eq!(self.keys_at(*i, on), self.keys_at(holder, on), "{at}: node {i}");
        }
    }
}

// spec/keys.md §1, §8: a record's `n` is at most one above what its basis reaches. A hostile writer's at the greatest
// number counts for nothing, or every later key would share it, and a grant without history would be handed what was
// written after an earlier one.
#[test]
fn a_key_numbered_past_its_basis() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.grants(0, "t", "#1", Write);
    let t = w.things["t"];
    w.lies(1, "t", |k, keys, _| {
        let mut r = keys.records.remove(k).unwrap();
        r.n = u64::MAX;
        keys.records.insert(osis_keys::key_id(&t, &r), r);
    });
    w.tell();
    w.grants_with(0, "t", "#2", Read, History::None);
    w.tell();
    let c = w.writes(0, "t", "between").unwrap();
    w.tell();
    w.grants_with(0, "t", "#3", Read, History::None);
    w.tell();
    assert!(w.hears(2, &c));
    assert!(!w.hears(3, &c));
}

// Not named: nothing a follower of M or a store of t holds has the ID of a member that never acted, though every key of
// M is boxed for it; and its names at two keys are two.
#[test]
fn a_member_that_never_acted_is_named_nowhere() {
    let mut w = team();
    let m = w.things["M"];
    w.nodes[0].engine.rotate_now(&m).unwrap();
    w.tell();
    let two = w.node(2);
    assert!(w.holds_bytes(0, two.as_bytes()));
    for i in [4, 5, 6] {
        assert!(!w.holds_bytes(i, two.as_bytes()), "node {i}");
    }
    let names: Vec<BTreeSet<[u8; 32]>> = w.keys_made("M").into_iter().map(|(_, k)| k.sealed_to.into_keys().map(|b| b.actor).collect()).collect();
    assert!(names.len() > 1 && names.iter().enumerate().all(|(i, a)| names[..i].iter().all(|b| a.is_disjoint(b))));
}

/// N, with admins #1 and #2, reads M, which #0 and #5 write and t is read by; #4 writes t and holds no more. #1 and #2
/// removed each other: #0 heard the one and #5 the other, and each rotated M. #4 has heard nothing.
fn forked() -> World {
    let mut w = World::new(6);
    w.make(&["N", "M"]);
    w.given(&[("N", "#1", Admin), ("N", "#2", Admin), ("M", "N", Read), ("M", "#5", Write), ("M", "#3", Read)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Write)]);
    w.writes(4, "t", "old").unwrap();
    w.tell();
    assert!(w.knows(4, "M", &["N"]).is_empty());
    let before = w.made_of("M");
    w.removes(1, "N", "#2");
    w.removes(2, "N", "#1");
    for others in [[2, 5, 4], [0, 1, 4]] {
        w.gone = others.into();
        w.tell();
    }
    assert_eq!(w.made_of("M") - before, 2, "each side rotated M");
    w.gone.clear();
    w
}

// The fork inside: t's writer is shown N where it divides M's keys, and asked for a side. With either it counts M's key of
// that side alone, rotates t no more than it must, and whom that side removed opens no key of t made after (the ears hear
// to that).
#[test]
fn a_fork_inside_an_actor_that_never_acted() {
    for with in [1, 2] {
        let mut w = forked();
        let before = w.made_of("t");
        w.tell();
        assert_eq!(w.knows(4, "M", &["N", "#5"]).first(), Some(&"N"), "shown where it divides");
        assert!(w.knows(4, "M", &["#3"]).is_empty(), "nobody else");
        w.sides(4, with);
        w.tell();
        let (m, side) = (w.things["M"], if with == 1 { 1 } else { 5 });
        let keys = w.nodes[4].engine.current_keys(&m);
        assert_eq!((keys.len(), &keys), (1, &w.nodes[side].engine.current_keys(&m)), "with {with}");
        w.writes(4, "t", "new").unwrap();
        w.tell();
        assert!(w.made_of("t") - before <= 2, "{} rotations", w.made_of("t") - before);
    }
}

// The grant that divides M's keys comes before the log that shows it does: the follower keeps it until it has that log,
// which it finds by it alone.
#[test]
fn what_divides_comes_before_why() {
    let mut w = forked();
    w.gone.insert(4);
    w.tell();
    let (m, n) = (w.things["M"], w.things["N"]);
    let pass = w.nodes[4].engine.open_pass();
    w.serve(0, 4, &Unit::log(m));
    w.nodes[4].engine.note_complete_pass(&Unit::log(m), pass).unwrap();
    w.nodes[4].engine.close_pass(pass).unwrap();
    w.nodes[4].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    w.nodes[4].tick().unwrap();
    assert!(w.nodes[4].engine.forks(usize::MAX).0.is_empty());
    assert_eq!(w.knows(4, "M", &["N"]), ["N"]);
    assert!(w.nodes[4].engine.follows_log(&n));
}

// No grant of a ring is shown for X where X shows none of the ring used: its readers are served no log that judges it.
#[test]
fn a_ring_nobody_used_is_not_shown() {
    let mut w = World::new(2);
    w.make(&["X", "M"]);
    w.given(&[("X", "M", Read), ("M", "X", Read), ("X", "#1", Write)]);
    let (x, m) = (w.things["X"], w.things["M"]);
    assert!(!w.nodes[0].engine.shows_used(&x, &m));
    let c = w.grants_of("M", "X")[0].id;
    assert!(w.nodes[0].engine.unit_bodies(&Unit::thing(x), &c).unwrap().is_empty());
}

// Held back (hostile): one that holds M shows its keys and not the grant that divides them. The follower is as one that
// has not heard, until another shows it.
#[test]
fn what_divides_held_back() {
    let mut w = forked();
    w.gone.insert(4);
    w.tell();
    let theirs: Vec<CommitId> = w.grants_of("M", "N").iter().map(|p| p.id).collect();
    hides(&mut w, 4, &theirs);
    let m = w.things["M"];
    let forks = |w: &World| w.nodes[4].engine.forks(usize::MAX).0.len();
    assert_eq!((w.nodes[4].engine.current_keys(&m).len(), forks(&w)), (2, 0));
    w.gone.clear();
    w.tell();
    assert_eq!((w.nodes[4].engine.current_keys(&m).len(), forks(&w)), (1, 1));
}

/// N reads M, which #1 and #2 write; t is read by M, and #4 reads t alone. N is boxed at a key of its own that counts.
fn written() -> World {
    let mut w = World::new(5);
    w.make(&["N", "M"]);
    w.given(&[("N", "#3", Read), ("M", "N", Read), ("M", "#1", Write), ("M", "#2", Write)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Read)]);
    w
}

// The lies of a writer of M (hostile): a box for nobody; one said sealed to a key that counts for nothing; one named by
// the secret of another member; a member marked closed that is not. Whoever holds M and whoever follows it count the same
// keys after each, and a rotation by each writer at most ends it.
#[test]
fn the_lies_of_a_writer() {
    type Lie = fn(&World, &KeyId, &mut Keys, &mut Secrets);
    let lies: [(&str, Lie); 5] = [
        ("a junk name", |_, k, keys, secrets| {
            let b = BoxKey { key: *k, actor: [7; 32] };
            keys.sealed_to.insert(b, [KeyId([8; 32])].into());
            secrets.boxes.insert(b, Value::Bytes(vec![7; 1200]));
        }),
        ("a false key", |w, k, keys, _| {
            let n = w.naming("M", "N");
            keys.sealed_to.insert(n.name(k, &w.actor("N")), [n.key(k, &KeyId([8; 32]))].into());
        }),
        ("another's secret", |w, k, keys, secrets| {
            let (n, one) = (w.actor("N"), w.naming("M", "#1"));
            let b = w.naming("M", "N").name(k, &n);
            let (to, boxed) = (keys.sealed_to.remove(&b).unwrap(), secrets.boxes.remove(&b).unwrap());
            keys.sealed_to.insert(one.name(k, &n), to);
            secrets.boxes.insert(one.name(k, &n), boxed);
        }),
        ("a false mark", |w, k, keys, secrets| {
            let b = w.naming("M", "N").name(k, &w.actor("N"));
            keys.sealed_to.insert(b, BTreeSet::new());
            secrets.boxes.remove(&b);
        }),
        ("a mark of nobody", |_, k, keys, _| drop(keys.sealed_to.insert(BoxKey { key: *k, actor: [7; 32] }, BTreeSet::new()))),
    ];
    let mut w = written();
    for (what, lie) in lies {
        let copy = w.copy();
        let before = w.made_of("M");
        let k = w.lies(1, "M", |k, keys, secrets| lie(&copy, k, keys, secrets));
        w.hands("M", &k, &[0, 2]);
        w.leaves(1);
        w.tell();
        w.alike("M", 0, &[4], what);
        assert!(!w.keys_at(0, "M").contains(&k), "{what}");
        // of #0, #1 and #2, each that heard of it before the others
        assert!((1..=4).contains(&(w.made_of("M") - before)), "{what}: {} made", w.made_of("M") - before);
        let rest = w.made_of("M");
        w.writes(2, "t", what).unwrap();
        w.tell();
        assert_eq!((w.made_of("M"), w.reads(4, "t").as_deref()), (rest, Some(what)), "{what}");
        w = copy;
    }
}

// One more lie: a box sealed to a key of N that a reader of N made, which counts for nothing. Who holds M sees the key
// fail by it, and so does who follows M, shown N's grant.
#[test]
fn a_box_sealed_to_a_key_that_fails() {
    let mut w = written();
    let j = w.lies(3, "N", |_, _, _| ());
    w.hands("N", &j, &[0, 1, 2]);
    w.tell();
    let copy = w.copy();
    let k = w.lies(1, "M", |k, keys, _| {
        let n = copy.naming("M", "N");
        keys.sealed_to.insert(n.name(k, &copy.actor("N")), [n.key(k, &j)].into());
    });
    w.hands("M", &k, &[0, 2]);
    w.tell();
    w.alike("M", 0, &[4], "after the lie");
    assert!(!w.keys_at(0, "M").contains(&k));
    let m = w.things["M"];
    w.nodes[0].engine.rotate_now(&m).unwrap();
    w.tell();
    w.alike("M", 0, &[4], "after a rotation");
}

// One removed from M knows its members' secrets still (hostile): it signs a key of M that marks N closed, which it is
// not, and a writer names that commit. Nobody who follows M is shown N by it, as it made no key.
#[test]
fn a_key_signed_by_one_removed_shows_nobody() {
    let mut w = written();
    let copy = w.copy();
    w.removes(0, "M", "#1");
    w.tell();
    let before = w.made.len();
    w.lies(1, "M", |k, keys, secrets| {
        let b = copy.naming("M", "N").name(k, &copy.actor("N"));
        keys.sealed_to.insert(b, BTreeSet::new());
        secrets.boxes.remove(&b);
    });
    let (m, junk) = (w.things["M"], w.made[before].id);
    w.serves(2, &w.made[before].clone()).unwrap();
    w.nodes[2].engine.rotate_naming(&m, junk).unwrap();
    w.tell();
    assert!(w.nodes[0].engine.gives(&junk) && w.nodes[4].engine.holds_commit(&junk));
    assert!(w.knows(4, "M", &["N"]).is_empty());
    w.alike("M", 0, &[4], "named");
}

// A key that cannot be judged (hostile): #1, lowered in Y, by which it wrote M, marks N closed in a key of M; #5, who
// reads M and follows Y, is shown the lowering as its header, and keeps the key until it has the rest. It made no key
// meanwhile, so it shows nobody N.
#[test]
fn a_key_not_judged_yet_shows_nobody() {
    let mut w = World::new(6);
    w.make(&["N", "Y", "M"]);
    w.given(&[("Y", "#1", Write), ("M", "Y", Write), ("M", "N", Read), ("M", "#5", Read)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Read)]);
    let copy = w.copy();
    w.lowers(0, "Y", "#1", Sync);
    w.note();
    let lowers = w.grants_of("Y", "#1").last().unwrap().id;
    let k = w.lies(1, "M", |k, keys, secrets| {
        let b = copy.naming("M", "N").name(k, &copy.actor("N"));
        keys.sealed_to.insert(b, BTreeSet::new());
        secrets.boxes.remove(&b);
    });
    let pass = w.nodes[5].engine.open_pass();
    for p in w.made.clone() {
        let _ = w.serves(5, &if p.id == lowers { header_of(&p) } else { p });
    }
    w.nodes[5].engine.close_pass(pass).unwrap();
    let lie = w.made_with("M", &k).id;
    assert!(w.nodes[5].engine.package(&lie).unwrap().is_some_and(|p| !CommitBlob::decode(&p.bytes).unwrap().parts.is_empty()), "kept");
    let (m, n) = (w.things["M"], w.grants_of("M", "N")[0].clone());
    let roles = CommitBlob::decode(&n.bytes).unwrap().header.aspects.iter().position(|a| a.ak.as_str() == "roles.0").unwrap();
    assert!(!w.nodes[5].engine.log_parts(&m, &n.id).unwrap().contains(&roles), "in M's log");
    w.gone = [0, 1, 2, 3].into();
    w.tell();
    assert!(w.knows(4, "M", &["N"]).is_empty());
}

// A leave opens no box: after N leaves M, who follows M names none of its boxes, and follows no log of it.
#[test]
fn a_leave_names_no_box() {
    let mut w = written();
    let (m, n) = (w.things["M"], w.actor("N"));
    let s = w.nodes[0].engine.grant_secrets(&m, &n)[0];
    w.grants(0, "N", "#1", Admin);
    w.nodes[1].engine.lower(&m, &Lowering { actor: n, new: None, retain: Some(false) }).unwrap();
    w.tell();
    let opened: Vec<Opens> = w.made.iter().filter_map(|p| CommitBlob::decode(&p.bytes).unwrap().header.role?.opens).collect();
    assert!(opened.iter().any(|o| o.secrets == [mark_secret(&s)]) && !opened.iter().any(|o| o.secrets.contains(&s)));
    let boxes: Vec<BoxKey> = w.keys_parts("M").into_iter().flat_map(|k| k.sealed_to.into_keys()).collect();
    let by = |s: [u8; 32]| boxes.iter().any(|b| osis_keys::BoxSecret::of(&s).name(&b.key, &n) == *b);
    assert!(by(s) && !by(mark_secret(&s)));
    assert!(w.knows(4, "M", &["N"]).is_empty());
}

// A ring of two and of three, rotated by a writer of X that holds X alone: X's new key is boxed to none whose current
// keys one removed from X still opens, until they have moved on (§6 Left out), and all come to rest. The grants it reads
// the ring by are sealed: who keeps X in a blind store is shown none of them.
#[test]
fn a_ring_through_a_writer_that_holds_one_thing() {
    for ring in [&["X", "M"][..], &["X", "M", "N"]] {
        let mut w = World::new(5);
        w.make(ring);
        // each reads the next: X M, M N, N X
        let edges: Vec<(&str, &str)> = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| (*b, *a)).collect();
        w.given(&edges.iter().map(|(on, to)| (*on, *to, Read)).collect::<Vec<_>>());
        // those that have X hold it alone, #4 having it through the ring
        for i in [1, 2, 3, 4] {
            for on in &ring[1..] {
                w.nodes[i].engine.unhold(Strong(w.things[on])).unwrap();
            }
        }
        w.given(&[("X", "#2", Read), ("X", "#3", Admin), ("M", "#4", Read)]);
        // which states so
        w.nodes.iter_mut().for_each(|p| { p.clock.advance(20_000); p.tick().unwrap(); });
        w.tell();
        // the writer takes up X, whose copies come ahead of every log
        w.grants_with(0, "X", "#1", Write, History::All);
        w.note();
        let pass = w.nodes[1].engine.open_pass();
        w.serve(0, 1, &Unit::thing(w.things["X"]));
        w.nodes[1].engine.close_pass(pass).unwrap();
        w.tell();
        assert!(w.nodes[3].engine.shows_used(&w.things["X"], &w.things["M"]));
        // every key in the ring was made again, sealed to the one before
        for on in ring {
            let t = w.things[on];
            w.nodes[0].engine.rotate_now(&t).unwrap();
            w.tell();
        }
        for (on, to) in edges.iter().filter(|(on, _)| *on != "X") {
            assert_eq!(w.knows(1, on, &[to]), [*to], "{ring:?}: the writer of X");
            let x = w.things["X"];
            w.nodes[3].engine.set_kept_at_readers(x, true).unwrap();
            for c in w.grants_of(on, to).iter().map(|p| p.id).collect::<Vec<_>>() {
                let kept = w.nodes[3].engine.unit_bodies(&Unit::kept(x), &c).unwrap();
                // #4's statement rests on the others', which go open by it
                assert!(*to != "X" || kept.iter().any(|e| !e.parts.is_empty()) && kept.iter().all(|e| e.form == osis_engine::sync::Form::Certificate || e.parts.is_empty()), "{ring:?}: sealed to a blind store of X");
            }
            assert!(!w.nodes[1].engine.closure_holds(&w.things[on]));
        }
        // the admin that holds X alone removes a reader and rotates; the rest of the ring hears later
        w.gone.insert(0);
        w.removes(3, "X", "#2");
        w.tell();
        w.writes(1, "X", "after").unwrap();
        w.tell();
        w.gone.clear();
        w.tell();
        w.writes(1, "X", "at rest").unwrap();
        w.tell();
        assert_eq!(w.reads(3, "X").as_deref(), Some("at rest"));
        for on in ring {
            let keys = w.keys_at(0, on);
            assert!(!keys.is_empty() && w.nodes[0].engine.boxes_owed(&w.things[on]) == 0, "{ring:?}: {on}");
        }
    }
}
