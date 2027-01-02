//! What a hostile writer signs of keys (spec/keys.md §1, §2, §7, §14): a key counts by what stands with it, a lie does nothing but to
//! its writer, and whoever may goes on.

use super::*;
use osis_schema::codec::Uint;
use osis_base::{Clock, KeyId, Value};
use osis_commit::CommitBlob;
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::{DataKey, Secret32};
use osis_engine::flows::Lowering;
use osis_schema::{Codec, RawKey};
use osis_schema::core_types::{Keys, SealId, Secrets};
use std::collections::BTreeSet;

/// What a hostile party writes of the keys of one thing.
#[derive(Default)]
struct Forged {
    keys: Keys,
    secrets: Secrets,
    /// The thing's creation record beside them, as its first commit has it.
    record: bool,
}

/// `pack` with the parts on `keep` alone.
fn showing(pack: &Package, keep: &[&str]) -> Package {
    let mut b = CommitBlob::decode(&pack.bytes).unwrap();
    let h = b.header.clone();
    b.parts.retain(|p| keep.contains(&h.aspects[p.ai].ak.as_str()));
    Package { bytes: b.encode(), ..pack.clone() }
}

/// A key record of `t` by one who made `key`, and its ID.
fn record(t: &Tid, key: &DataKey, n: u64) -> (KeyId, ct::KeyRecord) {
    let r = ct::KeyRecord { suite: 1.into(), n: Uint::new(n).unwrap(), check: key.check(t), floor: 0.into(), base: None };
    (osis_keys::key_id(t, &r), r)
}

fn made_up() -> DataKey {
    DataKey::new(Secret32::from_bytes([5; 32]))
}

impl World {
    /// Node `by` signs `f` on `on`, whatever the rules of a writer.
    fn forges(&mut self, by: usize, on: &str, f: Forged) -> CommitId {
        let t = self.is(on);
        let mut m = Mutation::new();
        if f.record {
            m.create(self.nodes[0].engine.get_typed(&t, &ct::CREATED).unwrap().unwrap());
        }
        let put = |field: u64, k: Value, v: Value| PathOp { path: vec![PathSeg::Field(field), PathSeg::Key(k)], op: Op::Put(v) };
        f.keys.records.iter().for_each(|(k, r)| _ = m.op(t, &ct::KEYS, put(0, k.to_value(), r.to_value())).unwrap());
        f.keys.sealed_to.iter().for_each(|(k, to)| _ = m.op(t, &ct::KEYS, put(1, k.to_value(), to.to_value())).unwrap());
        f.keys.carries.iter().for_each(|(k, c)| _ = m.op(t, &ct::KEYS, put(2, k.to_value(), c.to_value())).unwrap());
        f.secrets.seals.iter().for_each(|(k, b)| _ = m.op(t, &ct::SECRETS, put(0, k.to_value(), b.clone())).unwrap());
        f.secrets.history.iter().for_each(|(k, h)| _ = m.op(t, &ct::SECRETS, put(1, k.to_value(), h.to_value())).unwrap());
        let c = self.nodes[by].engine.commit_hostile(m).unwrap().unwrap();
        self.tick();
        c
    }

    /// Node `by` rotates `on`, `lies` made of what it writes at the new key; the commit as sent.
    fn lies(&mut self, by: usize, on: &str, lies: impl FnOnce(&KeyId, &mut Keys, &mut Secrets)) -> (KeyId, Package) {
        let t = self.is(on);
        let mut k = None;
        let pack = self.made_by(by, |w| k = Some(w.nodes[by].engine.rotate_lying(&t, lies).unwrap())).remove(0);
        self.tick();
        let sent = self.nodes[by].engine.take_forged(&pack.id);
        (k.unwrap(), sent.unwrap_or(pack))
    }

    fn keys_at(&self, i: usize, on: &str) -> BTreeSet<KeyId> {
        self.nodes[i].engine.current_keys(&self.is(on))
    }
}

// §4 Due, Properties: a writer makes a key sealed to nobody else. The next writer to act replaces it; revoked, it opens nothing more
#[test]
fn a_key_sealed_to_nobody() {
    let mut w = shared(4, &[("#1", Read), ("#2", Write), ("#3", Write)]);
    let alone = w.made_by(3, |w| w.rotates_to(3, "t", &["#3"]));
    w.away.insert(3);
    [0, 1, 2].into_iter().for_each(|i| w.hears(i, &alone[..1]));
    let c = w.writes(2, "t", "two").unwrap();
    w.tell();
    w.all_read("t", &[0, 1, 2], "two");
    assert!(w.opens(3, &c));
    w.revokes(0, "t", "#3").unwrap();
    w.tell();
    let c = w.writes(2, "t", "three").unwrap();
    w.tell();
    assert!(!w.opens(3, &c));
    w.all_read("t", &[0, 1, 2], "three");
    w.shut();
}

// §1, §8: a record's `n` is at most one above what its basis reaches. One at the greatest number counts for nothing, or every later key
// would share it, and one granted without history be handed what was written after an earlier such grant
#[test]
fn a_key_numbered_past_its_basis() {
    let mut w = shared(4, &[("#1", Write)]);
    let t = w.is("t");
    w.lies(1, "t", |k, keys, _| {
        let mut r = keys.records.remove(k).unwrap();
        r.n = Uint::capped(u64::MAX);
        keys.records.insert(osis_keys::key_id(&t, &r), r);
    });
    w.tell();
    w.grants_anew(0, "t", "#2", Read);
    w.tell();
    let c = w.writes(0, "t", "between").unwrap();
    w.tell();
    w.grants_anew(0, "t", "#3", Read);
    w.tell();
    assert!(w.opens(2, &c) && !w.opens(3, &c));
    w.all_read("t", &[2, 3], "between");
}

// §3, §14 False words: the lies a writer tells of whom its key is sealed to. Whoever reads `t` goes on, with a rotation by each other
// writer at most, and none after
#[test]
fn the_lies_of_a_writer() {
    type Lie = fn(&World, &KeyId, &mut Keys, &mut Secrets);
    let lies: [(&str, Lie); 4] = [
        ("a stranger's seal", |_, k, keys, secrets| {
            let b = SealId { key: *k, actor: osis_base::ActorId::from_bytes([7; 32]) };
            keys.sealed_to.insert(b, [osis_base::ActingKeyId([8; 32])].into());
            secrets.seals.insert(b, Value::Bytes(vec![7; 1200]));
        }),
        ("a false key", |w, k, keys, _| drop(keys.sealed_to.insert(SealId { key: *k, actor: w.who("F") }, [osis_base::ActingKeyId([8; 32])].into()))),
        ("another's seal", |w, k, keys, secrets| {
            let [n, one] = ["F", "#1"].map(|a| SealId { key: *k, actor: w.who(a) });
            let (to, sealed) = (keys.sealed_to.remove(&n).unwrap(), secrets.seals.remove(&n).unwrap());
            keys.sealed_to.insert(one, to);
            secrets.seals.insert(one, sealed);
        }),
        ("junk for a seal", |w, k, _, secrets| drop(secrets.seals.insert(SealId { key: *k, actor: w.who("F") }, Value::Bytes(vec![7; 1200])))),
    ];
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[3]);
    w.grants(0, "A", "#3", Read);
    w.actor(0, "F", "A");
    w.make(0, "t", "#0", &[1, 2, 3]);
    w.tell();
    w.given(&[("t", "F", Read), ("t", "#1", Write), ("t", "#2", Write)]);
    for (what, lie) in lies {
        let mut x = w.copy();
        let before = x.rotations(0, "t");
        let (_, sent) = x.lies(1, "t", |k, keys, secrets| lie(&w, k, keys, secrets));
        x.away.insert(1);
        [0, 2, 3].into_iter().for_each(|i| x.hears(i, std::slice::from_ref(&sent)));
        x.tell();
        x.writes(2, "t", what).unwrap();
        x.tell();
        x.all_read("t", &[0, 2, 3], what);
        let made = x.rotations(0, "t") - before;
        assert!(made <= 3, "{what}: {made} made");
        x.writes(2, "t", "at rest").unwrap();
        x.tell();
        assert_eq!(x.rotations(0, "t") - before, made, "{what}");
        x.all_read("t", &[0, 2, 3], "at rest");
    }
}

// §7: a history entry holds keys of its own thing alone. A writer of `t` names in one a key of A, which it saw: the next rotation hands
// it nothing of A
#[test]
fn a_history_naming_another_things_key() {
    let mut w = World::new(4);
    w.make(0, "A", "#0", &[1]);
    w.grants(0, "A", "#1", Read);
    w.make(0, "t", "#0", &[1, 2, 3]);
    w.tell();
    w.given(&[("t", "#1", Read), ("t", "#2", Write), ("t", "#3", Read)]);
    w.writes(0, "A", "its own").unwrap();
    w.tell();
    let (of_a, at) = (*w.keys_at(0, "A").first().unwrap(), *w.keys_at(0, "t").first().unwrap());
    let mut f = Forged::default();
    f.keys.carries.insert(at, [of_a].into());
    f.secrets.history.insert(at, ct::HistoryEntry { nonce: [0; 16], roles: BTreeSet::new(), sealed: vec![0; 80] });
    w.forges(2, "t", f);
    w.tell();
    w.revokes(0, "t", "#3").unwrap();
    w.tell();
    w.writes(0, "t", "on").unwrap();
    w.tell();
    w.all_read("t", &[0, 1, 2], "on");
    w.shut();
}

// §14: a key counts by any commit that makes it so. One revoked by the very commit that made a key signs its record again, three times:
// the key stands at every node, and nobody rotates
#[test]
fn a_copied_key_record_unmakes_no_key() {
    let mut w = shared(3, &[("#1", Write), ("#2", Write)]);
    let made = w.made_by(0, |w| w.revokes(0, "t", "#1").unwrap());
    let b = CommitBlob::decode(&made[0].bytes).unwrap();
    let ai = b.header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").unwrap();
    let (k, r) = ct::KEYS.decode(&read(&b, ai).unwrap()).unwrap().records.pop_first().unwrap();
    for _ in 0..3 {
        let mut f = Forged::default();
        f.keys.records.insert(k, r.clone());
        w.forges(1, "t", f);
    }
    w.tell();
    let before = w.rotations(0, "t");
    w.writes(2, "t", "two").unwrap();
    w.tell();
    assert_eq!(w.rotations(0, "t"), before, "nobody rotates");
    for i in [0, 2] {
        assert_eq!(w.keys_at(i, "t"), [k].into(), "node {i}");
    }
    w.all_read("t", &[0, 2], "two");
}

/// `t`, minted with F, the actor of A, which nodes 1 (at write) and 2 are behind.
fn derived() -> World {
    let mut w = World::new(3);
    w.make(0, "A", "#0", &[1, 2]);
    w.grants(0, "A", "#1", Write);
    w.grants(0, "A", "#2", Read);
    w.actor(0, "F", "A");
    w.make(0, "t", "F", &[1, 2]);
    w.tell();
    w
}

// §2 Freezing: a record of a derived key that is not the key its readers derive counts for nothing: `t` stays derived, and is written
// with no rotation
#[test]
fn a_false_record_of_a_derived_key() {
    let mut w = derived();
    let base = w.nodes[0].engine.core.actor(&w.who("F")).unwrap().keys.at(Read).id();
    let (_, mut r) = record(&w.is("t"), &made_up(), 1);
    r.base = Some(base);
    let mut f = Forged::default();
    f.keys.records.insert(osis_keys::key_id(&w.is("t"), &r), r);
    w.forges(1, "t", f);
    w.tell();
    let before = w.rotations(0, "t");
    w.writes(0, "t", "one").unwrap();
    w.tell();
    assert_eq!(w.rotations(0, "t"), before, "a write and no rotation");
    w.all_read("t", &[1, 2], "one");
}

// §2: a thing's keys derive until a key of its own counts. A revoked writer signs the record of `u` again beside a key of its own making,
// as the first commit of a thing born with one would, by a node of its that holds nothing of `u`: that key counts for nothing, and what is written goes on under the derived one
#[test]
fn a_record_signed_again_beside_a_key() {
    let mut w = derived();
    let before = w.nodes[1].copy().unwrap();
    w.make(0, "u", "F", &[1, 2]);
    w.tell();
    w.away.insert(1);
    w.revokes(0, "A", "#1").unwrap();
    w.tell();
    before.clock.advance(w.nodes[1].clock.now_wall_ms().0 - before.clock.now_wall_ms().0);
    let held = std::mem::replace(&mut w.nodes[1], before);
    let mut f = Forged { record: true, ..Default::default() };
    f.keys.records.extend([record(&w.is("u"), &made_up(), 1)]);
    let forged = w.forges(1, "u", f);
    let sent = w.nodes[1].engine.take_forged(&forged).unwrap();
    w.nodes[1] = held;
    [0, 2].into_iter().for_each(|i| _ = w.hears_some(i, std::slice::from_ref(&sent)));
    w.tell();
    let c = w.writes(0, "u", "one").unwrap();
    w.tell();
    w.all_read("u", &[0, 2], "one");
    assert!(!w.opens(1, &c));
}

// §4 Asked, spec/crypto.md §1: nothing is sealed to an invalid key. An actor whose key is one is granted: no key is sealed to it, and the
// rest goes on
#[test]
fn an_actor_that_nothing_seals_to() {
    let mut w = shared(4, &[("#1", Admin), ("#2", Write), ("#3", Read)]);
    let (t, me) = (w.is("t"), w.who("#1"));
    let k = osis_base::ActingKey::new([7; osis_base::SIGN_KEY_LEN], [0xff; osis_base::KEM_KEY_LEN]);
    let bad = osis_base::ActorRecord { keys: osis_base::ActingKeySet::one(k), kind: osis_base::ActorKind::Freestanding, nonce: [0; 32] };
    w.nodes.iter_mut().for_each(|p| _ = p.engine.learn_records(vec![osis_commit::Record::Actor(bad.clone())]).unwrap());
    w.nodes[1].engine.grant_by(&t, bad.id(), &grant(Read), me).unwrap().unwrap();
    w.tell();
    w.revokes(0, "t", "#3").unwrap();
    w.tell();
    let c = w.writes(2, "t", "two").unwrap();
    w.tell();
    assert!(!w.opens(3, &c));
    w.all_read("t", &[0, 1, 2], "two");
}

// §1 Who adds: a reader's seals are there only beside a grant that applies. Node 1, that may not grant any more and has not heard, seals
// t's key to node 2: neither is
#[test]
fn seals_beside_a_grant_that_does_not_apply() {
    let mut w = shared(4, &[("#3", Read)]);
    w.grants_with(0, "t", "#1", &ct::Grant { may_grant: true, ..grant(Read) }, History::All);
    w.tell();
    let (t, one) = (w.is("t"), w.who("#1"));
    let lowered = w.made_by(0, |w| _ = w.nodes[0].engine.lower(&t, &Lowering { actor: one, new: Some(grant(Read)), retain: None }).unwrap());
    let grants = w.made_by(1, |w| w.grants(1, "t", "#2", Read));
    let at = CommitBlob::decode(&grants[0].bytes).unwrap().header.aspects.iter().position(|a| a.ak.as_str() == "keys.0").unwrap();
    for before in [true, false] {
        let mut p = w.nodes[3].copy().unwrap();
        let pass = p.engine.open_pass();
        let order: Vec<&Package> = if before { grants.iter().chain(&lowered).collect() } else { lowered.iter().chain(&grants).collect() };
        for (n, x) in order.iter().enumerate() {
            p.receive(x).unwrap();
            if before && n + lowered.len() + 1 == order.len() {
                assert_eq!(p.engine.part_valid(&grants[0].id, at), Some(true));
            }
        }
        assert_eq!(p.engine.part_valid(&grants[0].id, at), Some(false), "before {before}");
        p.engine.close_pass(pass).unwrap();
    }
}

// §14 Frozen, §9: the key of a commit that waits for one it names is frozen: nobody writes under it, and it is kept, so it counts as soon
// as that comes
#[test]
fn a_frozen_key_is_kept() {
    let mut w = shared(5, &[("#1", Admin), ("#2", Read), ("#3", Write)]);
    let t = w.is("t");
    let grants = w.made_by(0, |w| w.grants(0, "t", "#4", Read));
    w.hears(1, &grants);
    let revokes = w.made_by(1, |w| w.revokes(1, "t", "#2").unwrap());
    let key = *w.keys_at(1, "t").first().unwrap();
    let pass = w.nodes[3].engine.open_pass();
    // apart from its grant part a role commit is as nothing (spec/commits.md §2 Held whole)
    assert!(!w.hears_some(3, &[showing(&grants[0], &["keys.0", "secrets.0"])]));
    w.hears(3, &revokes);
    assert!(w.nodes[3].engine.pends(&revokes[0].id));
    assert_eq!(w.nodes[3].engine.frozen(&t), [key].into());
    let c = w.writes(3, "t", "meanwhile").unwrap();
    assert!(!w.nodes[3].engine.package(&c).unwrap().unwrap().under.iter().any(|x| x.2 == key));
    w.hears(3, &grants);
    assert!(w.nodes[3].engine.holds_commit(&revokes[0].id) && w.nodes[3].engine.frozen(&t).is_empty());
    assert!(w.keys_at(3, "t").contains(&key));
    w.nodes[3].engine.close_pass(pass).unwrap();
}

// §9: the seals of the newest key, come before its record, are no spent key's: a node shown the record after them opens the key
#[test]
fn seals_shown_before_their_keys_record_are_kept() {
    let mut w = shared(2, &[("#1", Read)]);
    let t = w.is("t");
    let made = w.made_by(0, |w| w.nodes[0].engine.rotate_now(&t).unwrap()).remove(0);
    w.hears(1, &[showing(&made, &["secrets.0"])]);
    assert!(w.nodes[1].engine.holds_commit(&made.id));
    w.hears(1, std::slice::from_ref(&made));
    assert_eq!((w.keys_at(1, "t"), w.nodes[1].engine.stranded(&t)), (w.keys_at(0, "t"), None));
}

// §9 After it went: what goes of a key that does not count is its seals. Once it counts again nobody writes under it, as whom it is
// sealed to is not known any more: the next writer makes another, and all who may read on
#[test]
fn a_key_that_counts_again_once_its_seals_went() {
    let mut w = shared(6, &[("#1", Admin), ("#2", Admin), ("#3", Read), ("#4", Write), ("#5", Read)]);
    let t = w.is("t");
    // node 2 revokes 1, which revokes 3 unheard; node 0, having heard neither, revokes 2, so that one's revoke falls
    let ends_1 = w.made_by(2, |w| w.revokes(2, "t", "#1").unwrap());
    let ends_3 = w.made_by(1, |w| w.revokes(1, "t", "#3").unwrap());
    let ends_2 = w.made_by(0, |w| w.revokes(0, "t", "#2").unwrap());
    let k = *w.keys_at(1, "t").first().unwrap();
    w.hears(4, &[&ends_1[..], &ends_3].concat());
    assert!(!w.keys_at(4, "t").contains(&k));
    w.hears(4, &ends_2);
    let three = w.who("#3");
    assert_eq!(w.nodes[4].engine.core.role_now(&three, &t), None, "the revoke that made it stands again");
    assert!(!w.keys_at(4, "t").contains(&k) && !w.nodes[4].engine.may_encrypt(&t));
    assert_eq!(crate::common::repairs(&w.nodes[4], t), Some(Write), "a repair makes the key first, as a write does");
    w.away = [1, 2].into();
    let c = w.writes(4, "t", "on").unwrap();
    w.tell();
    assert!(!w.opens(3, &c));
    w.all_read("t", &[0, 4, 5], "on");
}

// spec/commits.md §2 Held whole: whoever holds or held a role signs a role commit that ends all or makes it an admin, and hands out its
// header alone: it is as nothing, and nobody is stopped
#[test]
fn a_header_alone_stops_nobody() {
    for revoked in [false, true] {
        let mut w = shared(4, &[("#1", Read), ("#2", Read), ("#3", Write)]);
        let t = w.is("t");
        if revoked {
            w.revokes(0, "t", "#1").unwrap();
            w.away.insert(1);
            w.tell();
        }
        for (ends, list) in [(false, None), (true, Some(&[][..]))] {
            let grants: Vec<_> = if ends { ["#0", "#1", "#2", "#3"].iter().map(|a| (w.who(a), None)).collect() } else { vec![(w.who("#1"), Some(grant(Admin)))] };
            let Ok(Some(c)) = w.nodes[1].engine.sign_role(&t, list, &grants, &[]) else { continue };
            let bare = showing(&w.nodes[1].engine.take_forged(&c).unwrap(), &[]);
            for i in [0, 2, 3] {
                assert!(!w.hears_some(i, std::slice::from_ref(&bare)));
                assert!(!w.nodes[i].engine.holds_commit(&c) && !w.nodes[i].engine.pends(&c), "revoked {revoked}, ends {ends}");
            }
        }
        w.away.insert(1);
        w.revokes(0, "t", "#2").unwrap();
        w.tell();
        let c = w.writes(3, "t", "on").unwrap();
        w.tell();
        w.all_read("t", &[0, 3], "on");
        assert!(!w.opens(2, &c));
    }
}
