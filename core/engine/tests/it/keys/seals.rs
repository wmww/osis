//! Whom a key is sealed to (spec/keys.md §3), and what a writer's lies about it do: who holds a thing and who has its
//! permissions unit alone count the same keys.

use super::*;
use osis_schema::core_types::{SealId, Keys, Secrets};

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

    /// How many keys of `on` were made.
    pub(super) fn made_of(&self, on: &str) -> usize {
        self.keys_made(on).len()
    }

    /// Each key of `on` made, with the part that made it.
    fn keys_made(&self, on: &str) -> Vec<(KeyId, Keys)> {
        self.keys_parts(on).into_iter().filter_map(|k| Some((*k.records.keys().next()?, k))).collect()
    }

    pub(super) fn keys_parts(&self, on: &str) -> Vec<Keys> {
        let t = self.things[on];
        let parts = self.made.iter().map(|p| CommitBlob::decode(&p.bytes).unwrap()).filter(|b| b.header.aspects[0].tid == t);
        parts.filter_map(|b| part(&b, b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0")?)).map(|v| ct::KEYS.decode(&v).unwrap()).collect()
    }

    /// Who holds M and who has its permissions unit alone hold the same current keys of it.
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

/// N, with admins #1 and #2, reads M, which #0 and #5 write and t is read by; #4 writes t and holds no more. #1 and #2
/// removed each other: #0 heard the one and #5 the other, and each rotated M. #4 has heard nothing.
fn forked() -> World {
    osis_base::copying::cached("seals forked", build_forked, World::copy)
}

fn build_forked() -> World {
    let mut w = World::new(6);
    w.make(&["N", "M"]);
    w.given(&[("N", "#1", Admin), ("N", "#2", Admin), ("M", "N", Read), ("M", "#5", Write), ("M", "#3", Read)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Write)]);
    w.writes(4, "t", "old").unwrap();
    w.tell();
    let before = w.made_of("M");
    w.removes(1, "N", "#2");
    w.removes(2, "N", "#1");
    for others in [&[2, 5, 4][..], &[0, 1, 3, 4]] {
        w.gone = others.iter().copied().collect();
        w.tell();
    }
    assert_eq!(w.made_of("M") - before, 2, "each side rotated M");
    w.gone.clear();
    w
}

// The fork inside: t's writer has N's permissions unit by M's, and is asked for a side. With either it counts M's key of
// that side alone, rotates t no more than it must, and whom that side removed opens no key of t made after (the ears hear
// to that).
#[test]
fn a_fork_inside_an_actor_two_down() {
    for with in [1, 2] {
        let mut w = forked();
        let before = w.made_of("t");
        w.tell();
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

/// N reads M, which #1 and #2 write; t is read by M, and #4 reads t alone. t's key is sealed to N's own key, one that counts.
fn written() -> World {
    let mut w = World::new(5);
    w.make(&["N", "M"]);
    w.given(&[("N", "#3", Read), ("M", "N", Read), ("M", "#1", Write), ("M", "#2", Write)]);
    w.mint("t", "M");
    w.given(&[("t", "#4", Read)]);
    w
}

// The lies of a writer of M (hostile): a seal to a stranger; one said sealed to a key not heard of; one put
// for another member; an actor marked closed that is not. Whoever holds M and whoever has its permissions unit count the
// same keys after each, and a rotation by each writer at most ends it.
#[test]
fn the_lies_of_a_writer() {
    type Lie = fn(&World, &KeyId, &mut Keys, &mut Secrets);
    let lies: [(&str, Lie); 5] = [
        ("a stranger's seal", |_, k, keys, secrets| {
            let b = SealId { key: *k, actor: Actor::Thing(Tid::from_bytes([7; 15])) };
            keys.sealed_to.insert(b, [KeyId([8; 32])].into());
            secrets.seals.insert(b, Value::Bytes(vec![7; 1200]));
        }),
        ("a false key", |w, k, keys, _| drop(keys.sealed_to.insert(SealId { key: *k, actor: w.actor("N") }, [KeyId([8; 32])].into()))),
        ("another's seal", |w, k, keys, secrets| {
            let [n, one] = ["N", "#1"].map(|a| SealId { key: *k, actor: w.actor(a) });
            let (to, sealed) = (keys.sealed_to.remove(&n).unwrap(), secrets.seals.remove(&n).unwrap());
            keys.sealed_to.insert(one, to);
            secrets.seals.insert(one, sealed);
        }),
        ("a false mark", |w, k, keys, secrets| {
            let b = SealId { key: *k, actor: w.actor("N") };
            keys.sealed_to.insert(b, BTreeSet::new());
            secrets.seals.remove(&b);
        }),
        ("a mark of a stranger", |_, k, keys, _| drop(keys.sealed_to.insert(SealId { key: *k, actor: Actor::Thing(Tid::from_bytes([7; 15])) }, BTreeSet::new()))),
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

// One more lie: a seal to a key of N that a reader of N made, which counts for nothing. Who holds M sees the key
// fail by it, and so does who has M's permissions unit alone.
#[test]
fn a_seal_to_a_key_that_fails() {
    let mut w = written();
    // a writer of N once, removed since: its key could have applied, and fails
    w.grants(0, "N", "#3", Write);
    w.removes(0, "N", "#3");
    w.note();
    [1, 2, 4].into_iter().for_each(|i| w.sync(i));
    let j = w.lies(3, "N", |_, _, _| ());
    w.hands("N", &j, &[0, 1, 2]);
    w.tell();
    let copy = w.copy();
    let k = w.lies(1, "M", |k, keys, _| {
        keys.sealed_to.insert(SealId { key: *k, actor: copy.actor("N") }, [j].into());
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

/// The parts a node holds of role commit `c`.
fn parts_held(p: &mut Peer, c: &CommitId) -> Vec<String> {
    let b = CommitBlob::decode(&p.engine.package(c).unwrap().unwrap().bytes).unwrap();
    b.parts.iter().map(|p| b.header.aspects[p.ai].ak.to_string()).collect()
}

// spec/keys.md §9: what goes of a key that does not count is its seals. Once it counts again nobody writes under it, as
// whom it is sealed to is not known any more: the next writer makes another, and all who may read on.
#[test]
fn a_key_that_counts_again_once_its_seals_went() {
    let mut w = World::new(6);
    w.make(&["t"]);
    w.given(&[("t", "#1", Admin), ("t", "#2", Admin), ("t", "#3", Read), ("t", "#4", Write), ("t", "#5", Read)]);
    let t = w.things["t"];
    w.gone.extend(0..6);
    // #2 removes #1, which removes #3 unheard; #0, having heard neither, removes #2, so that one's removal falls
    let ends_1 = w.aside(2, |w| w.removes(2, "t", "#1"));
    let ends_3 = w.aside(1, |w| w.removes(1, "t", "#3"));
    let ends_2 = w.aside(0, |w| w.removes(0, "t", "#2"));
    let k = *w.keys_at(1, "t").first().unwrap();
    for p in ends_1.iter().chain(&ends_3) {
        w.serves(4, p).unwrap();
    }
    assert!(!w.keys_at(4, "t").contains(&k));
    assert_eq!(parts_held(&mut w.nodes[4], &ends_3[0].id), ["keys.0", "roles.0"]);
    for p in &ends_2 {
        w.serves(4, p).unwrap();
    }
    assert_eq!(w.role(4, "t", "#3"), None, "the removal that made it stands again");
    assert!(!w.keys_at(4, "t").contains(&k) && !w.nodes[4].engine.may_encrypt(&t));
    w.gone.clear();
    w.gone.insert(1);
    let c = w.writes(4, "t", "on").unwrap();
    w.tell();
    assert!(!w.hears(3, &c));
    assert_eq!([0, 4, 5].map(|i| w.reads(i, "t")), [(); 3].map(|()| Some("on".into())));
}

// spec/keys.md §1 Who adds, §9: a reader that may grant seals, beside its grant, one it grants nothing: its part needs
// write. That is told by its seals, so they stay with the record of the derived key that fails by it.
#[test]
fn a_seal_for_another_beside_a_grant_is_judged_as_long_as_its_commit() {
    use crate::common::forge::{signed, swap};
    let mut w = World::new(3);
    w.make(&["M"]);
    w.may_grant("M", "#1", Read);
    w.grants(0, "M", "#2", Read);
    w.mint("t", "M");
    let t = w.things["t"];
    let [who, other] = [6, 7].map(|n| osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([n; 32])).keys().clone());
    let made = w.aside(1, |w| drop(w.nodes[1].engine.grant(&t, Actor::Key(who.id()), &ct::Grant { keys: Some(who.clone()), ..grant(Read) }).unwrap()));
    let honest = CommitBlob::decode(&made[0].bytes).unwrap();
    let h = &honest.header;
    let osis_commit::Paths::One(path) = &h.path else { panic!() };
    let mut cb = osis_commit::CommitBuilder::new(h.kind, h.ts, h.author, path.clone(), h.form);
    cb.role = h.role.clone();
    for p in &honest.parts {
        let a = &h.aspects[p.ai];
        let delta = osis_base::decode(&p.delta, &osis_base::Limits::DEFAULT).unwrap();
        let delta = if a.ak.as_str() == "secrets.0" { swap(&delta, &who.id().0, &other.id().0) } else { delta };
        cb.aspects.push(osis_commit::AspectWrite::new(t, a.ak.clone(), a.lo, a.hi, osis_base::encode(&delta)));
    }
    let forged = signed(&mut w.nodes[1].engine, cb).unwrap();
    let pack = Package { id: forged.id(), bytes: forged.encode(), ..made[0].clone() };
    for (pack, valid) in [(&made[0], true), (&pack, false)] {
        for i in [0, 2] {
            let mut p = w.nodes[i].copy().unwrap();
            p.receive(pack).unwrap();
            let at = forged.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").unwrap();
            assert_eq!(p.engine.part_valid(&pack.id, at), Some(valid), "node {i}");
            assert_eq!(parts_held(&mut p, &pack.id), ["keys.0", "roles.0", "secrets.0"], "node {i}");
        }
    }
}

// spec/keys.md §1 Who adds: a reader's seals are there only beside a grant that applies. #1, that may not grant any more
// and has not heard, seals t's key to #2: the seal is none, nor is the grant.
#[test]
fn seals_beside_a_grant_that_does_not_apply() {
    let mut w = World::new(4);
    w.make(&["t"]);
    w.may_grant("t", "#1", Read);
    w.given(&[("t", "#3", Read)]);
    w.gone.extend(0..4);
    let lowered = w.aside(0, |w| w.lowers(0, "t", "#1", Read));
    let grants = w.aside(1, |w| w.grants_with(1, "t", "#2", Read, History::All)).pop().unwrap();
    let at = CommitBlob::decode(&grants.bytes).unwrap().header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").unwrap();
    let two = shown(&mut w.nodes[2]);
    let mut p = w.nodes[3].copy().unwrap();
    let passes = [p.engine.open_pass(), w.nodes[3].engine.open_pass()];
    [&grants].into_iter().chain(&two).for_each(|x| _ = p.receive(x).unwrap());
    assert_eq!(p.engine.part_valid(&grants.id, at), Some(true));
    for x in lowered.iter().chain([&grants]).chain(&two) {
        p.receive(x).unwrap();
        w.serves(3, x).unwrap();
    }
    for e in [&p.engine, &w.nodes[3].engine] {
        assert_eq!(e.part_valid(&grants.id, at), Some(false));
        assert_eq!(e.roster(&w.things["t"]).get(&w.actor("#1")).map(|g| g.role), Some(Read));
    }
    p.engine.close_pass(passes[0]).unwrap();
    w.nodes[3].engine.close_pass(passes[1]).unwrap();
}

// A ring of two and of three, rotated by a writer of X that holds X alone: X's new key is sealed to none whose current
// keys one removed from X still opens, until they have moved on (§6 Left out), and all come to rest. It has
// the grants of the ring by the permissions units.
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
        w.nodes.iter_mut().for_each(|p| { p.clock.advance(20_000); p.tick().unwrap(); });
        w.tell();
        // the writer takes up X, whose copies come ahead of every permissions unit
        w.grants_with(0, "X", "#1", Write, History::All);
        w.note();
        let pass = w.nodes[1].engine.open_pass();
        w.serve(0, 1, &Unit::thing(w.things["X"]));
        w.nodes[1].engine.close_pass(pass).unwrap();
        w.tell();
        // every key in the ring was made again, sealed to the one before
        for on in ring {
            let t = w.things[on];
            w.nodes[0].engine.rotate_now(&t).unwrap();
            w.tell();
        }
        for (on, to) in edges.iter().filter(|(on, _)| *on != "X") {
            assert_eq!(w.knows(1, on, &[to]), [*to], "{ring:?}: the writer of X");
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
            assert!(!keys.is_empty() && w.nodes[0].engine.seals_owed(&w.things[on]) == 0, "{ring:?}: {on}");
        }
    }
}
