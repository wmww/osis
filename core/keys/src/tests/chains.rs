//! Real keys, from the writer that makes them to a reader that holds only what is kept.

use super::{at, commit, said, tid};
use crate::{Earlier, Found, Heard, Made, Said, KeyWriter, Readers, Ring, Rotation, Seal, ThingKeys, World, due, granted, missing, unspent};
use crate::{Roster, derived_id, rest, well_formed};
use osis_base::{Actor, ActorKeys, KeyActorId, KeyId, Tid};
use osis_crypto::{KeyActor, SeededRng, Secret32};
use osis_schema::core_types::{Keys, Secrets};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

const X: Tid = Tid::from_bytes([1; 15]);
const M: Tid = Tid::from_bytes([2; 15]);

fn person(n: u8) -> KeyActor {
    KeyActor::from_seed(&Secret32::from_bytes([n; 32]))
}

/// Things' parts as every node holds them, with one writer's ring.
struct Scene {
    parts: Vec<(Tid, Keys, Secrets)>,
    world: World,
    /// Keys that do not count and that a held section names.
    written: BTreeSet<KeyId>,
    ring: Ring,
    key_actors: BTreeMap<KeyActorId, ActorKeys>,
    secrets: BTreeMap<Actor, [u8; 32]>,
    rng: SeededRng,
}

impl Scene {
    fn new() -> Scene {
        let mut ring = Ring::default();
        ring.act_as(person(0));
        let all = (0..12).map(|n| Actor::Key(person(n).id())).chain([X, M, tid(9)].map(Actor::Thing)).chain([Actor::PUBLIC]);
        Scene { secrets: all.map(|a| (a, super::secret_of(&a))).collect(), parts: Vec::new(), world: World::new(), written: BTreeSet::new(), ring, key_actors: (0..12).map(|n| (person(n).id(), person(n).keys().clone())).collect(), rng: SeededRng::from_u64(1) }
    }
    fn writer(&mut self, thing: Tid) -> KeyWriter<'_> {
        KeyWriter { thing, world: &self.world, ring: &mut self.ring, key_actors: &self.key_actors, secrets: &self.secrets, earlier: Earlier { written: &self.written, allowed: &|_| true }, rng: &mut self.rng }
    }
    fn add(&mut self, thing: Tid, m: Made) {
        assert_eq!(well_formed(&thing, &m.supersedes, &m.keys, Some(&m.secrets)), Ok(()));
        let of = self.takes(commit(self.parts.len() as u8), &m);
        std::sync::Arc::make_mut(self.world.entry(thing).or_default()).add(&of, true, |_, _| true);
        self.parts.push((thing, m.keys, m.secrets));
    }
    /// The keys every node knows of.
    fn known(&self) -> BTreeSet<KeyId> {
        self.parts.iter().flat_map(|p| p.1.records.keys()).copied().collect()
    }
    fn takes(&self, c: osis_base::CommitId, m: &Made) -> Said {
        said(c, &m.supersedes, &m.keys, Some(&m.secrets), self.known(), Found::default())
    }
    fn names(&self, k: &Keys, s: &Secrets) -> crate::Names {
        super::names(k, &s.boxes.keys().copied().collect(), self.known())
    }
    fn rotate(&mut self, thing: Tid, readers: &Readers, anew: bool) -> KeyId {
        let (id, made) = self.writer(thing).rotate(Rotation { readers, closed: &BTreeSet::new(), anew }).unwrap();
        self.add(thing, made);
        id
    }
    fn boxes(&mut self, thing: Tid, seals: Vec<Seal>) {
        let mut out = Made::default();
        self.writer(thing).boxes(&mut out, seals).unwrap();
        self.add(thing, out);
    }
    /// What `who` opens of the parts still kept: those writing at an unspent key.
    fn opened_by(&self, who: &KeyActor) -> Ring {
        let kept = unspent(&self.world);
        let mut ring = Ring::default();
        ring.act_as(who.clone());
        let rests: BTreeMap<KeyId, [u8; 32]> = self.parts.iter().flat_map(|(t, k, _)| k.records.iter().map(|(id, r)| (*id, rest(t, r)))).collect();
        let parts: Vec<_> = self.parts.iter().filter(|(t, k, s)| written_at(k, s).iter().any(|k| kept[t].contains(k))).collect();
        let mut found = vec![Found::default(); parts.len()];
        let names: Vec<_> = parts.iter().map(|(_, k, s)| self.names(k, s)).collect();
        while parts.iter().zip(&names).zip(&mut found).any(|(((t, k, s), n), f)| ring.open(t, k, s, n, |id| rests.get(id).filter(|_| kept[t].contains(id)).copied(), f)) {}
        assert!(found.iter().all(|f| f.boxes.values().all(|b| *b) && f.history.values().all(BTreeSet::is_empty)), "an honest part's word holds");
        ring
    }
}

/// The keys a part writes at.
fn written_at(k: &Keys, s: &Secrets) -> BTreeSet<KeyId> {
    k.records.keys().chain(s.boxes.keys().map(|b| &b.key)).chain(s.history.keys()).copied().collect()
}

// spec/keys.md §9; Growth: after any run of rotations, grants with and without history, and removals,
// every reader opens, from the kept keys alone, exactly the keys made under a floor of its own or above,
// and nothing kept but the tips carries anything
proptest! {
    #[test]
    fn the_kept_keys_give_all_a_reader_may_read(steps in proptest::collection::vec((0u8..4, 1u8..8), 1..14)) {
        let mut s = Scene::new();
        let mut readers = Readers::from([(Actor::Key(person(0).id()), 0)]);
        // granted once each: one removed and granted again opens what it did before
        let mut granted_once = readers.keys().copied().collect::<BTreeSet<_>>();
        // per key made: its floor
        let mut made = vec![(s.rotate(X, &readers, false), 0)];
        for (step, n) in steps {
            let who = Actor::Key(person(n).id());
            let floor_of = |s: &Scene, k: &KeyId| s.world[&X].records[k].floor;
            match step {
                // granted with history: boxed at every tip, as it would be by a re-seal
                0 if granted_once.insert(who) => {
                    let ring = s.ring.clone();
                    let seals = granted(&s.world, &X, &who, 0, |k| ring.holds(&X, k));
                    readers.insert(who, 0);
                    s.boxes(X, seals);
                }
                1 if granted_once.insert(who) => {
                    let n = made.iter().map(|_| 1u64).sum::<u64>() + 1;
                    readers.insert(who, n);
                    let k = s.rotate(X, &readers, true);
                    prop_assert_eq!(s.world[&X].records[&k].n, n);
                    made.push((k, n));
                }
                2 => {
                    readers.remove(&who);
                    let k = s.rotate(X, &readers, false);
                    let f = floor_of(&s, &k);
                    prop_assert_eq!(f, *readers.values().max().unwrap());
                    made.push((k, f));
                }
                _ => {
                    let k = s.rotate(X, &readers, false);
                    let f = floor_of(&s, &k);
                    made.push((k, f));
                }
            }
            // a floor leaves readers of a lesser one without a way past it until the tips are re-sealed
            let ring = s.ring.clone();
            let owed = missing(&s.world, &Roster { thing: &X, readers: &readers, author_reads: &|_| true, passed: true }, |k| ring.holds(&X, k));
            if !owed.is_empty() {
                s.boxes(X, owed);
            }
        }
        for (a, floor) in &readers {
            let who = (0..12).map(person).find(|p| Actor::Key(p.id()) == *a).unwrap();
            let ring = s.opened_by(&who);
            for (k, f) in &made {
                prop_assert_eq!(ring.holds(&X, k), f >= floor, "floor {} at a key of floor {}", floor, f);
                prop_assert!(ring.roles(&X, k).is_some() || !ring.holds(&X, k));
            }
        }
        let kept = &unspent(&s.world)[&X];
        prop_assert_eq!(kept, &s.world[&X].tips());
        let carried: usize = s.world[&X].carries.iter().filter(|(k, _)| kept.contains(k)).map(|(_, c)| c.len()).sum();
        prop_assert!(carried <= made.len() * kept.len().min(2), "kept history is linear in the rotations: {} of {} keys, {} kept", carried, made.len(), kept.len());
    }
}

// spec/keys.md §2 Freezing: a thing read through its mint admin alone has a key per key of it; a grant
// records the newest with what the grant's author holds, the grantee reads what was written before, and a
// rotation of the mint admin makes one due
#[test]
fn a_derived_key_becomes_an_ordinary_one() {
    let mut s = Scene::new();
    let (me, guest) = (Actor::Key(person(0).id()), Actor::Key(person(5).id()));
    let own = Readers::from([(me, 0)]);
    let (m1, m2) = (s.rotate(M, &own, false), s.rotate(M, &own, false));
    let (d1, d2) = (s.ring.derive(&X, &M, &m1).unwrap(), s.ring.derive(&X, &M, &m2).unwrap());
    assert_ne!(d1, d2);
    assert_eq!(derived_id(&X, &m2, &s.ring.key(&X, &d2).unwrap().check(&X)), d2);
    let mut out = Made::default();
    assert_eq!(s.writer(X).freeze(&mut out, &M, &m2).unwrap(), d2, "the name it had");
    // the world its author then boxes the grantee in
    let mut after = s.world.clone();
    std::sync::Arc::make_mut(after.entry(X).or_default()).add(&s.takes(commit(90), &out), true, |_, _| true);
    let ring = s.ring.clone();
    let seals = granted(&after, &X, &guest, 0, |k| ring.holds(&X, k));
    s.world = after;
    s.writer(X).boxes(&mut out, seals).unwrap();
    assert!(!crate::needs_write(&out.keys, &out.secrets.boxes.keys().copied().collect(), &out.secrets.history.keys().copied().collect(), &s.names(&out.keys, &out.secrets), &BTreeSet::from([guest]), Some(M)), "a grant is all it takes");
    s.world.remove(&X);
    s.add(X, out);
    let reads = s.opened_by(&person(5));
    assert!(reads.holds(&X, &d1) && reads.holds(&X, &d2) && !reads.holds(&M, &m2), "the thing's history, and nothing of its mint admin");
    let readers = Readers::from([(Actor::Thing(M), 0), (guest, 0)]);
    let judge = |s: &Scene| due(&s.world, &Roster { thing: &X, readers: &readers, author_reads: &|_| true, passed: true }, None);
    assert_eq!(judge(&s), None);
    s.rotate(M, &own, false);
    assert!(judge(&s).is_some());
    let k = s.rotate(X, &readers, false);
    assert_eq!(judge(&s), None);
    assert!(s.opened_by(&person(5)).holds(&X, &d1) && s.opened_by(&person(5)).holds(&X, &k));
}

// spec/keys.md §3, §7: nothing false enters a ring: a box or a history entry holding another secret than
// its key's gives nothing, whoever wrote it, and the true one beside it is still taken
#[test]
fn a_false_secret_is_not_taken() {
    let mut s = Scene::new();
    let guest = Actor::Key(person(5).id());
    let readers = Readers::from([(Actor::Key(person(0).id()), 0), (guest, 0)]);
    let (k1, k2) = (s.rotate(X, &readers, false), s.rotate(X, &readers, false));
    let (_, keys, secrets) = s.parts[1].clone();
    let rests = |id: &KeyId| s.parts.iter().find_map(|(_, k, _)| k.records.get(id)).map(|r| rest(&X, r));
    // the second key's box, put where the first one's goes
    let mut swapped = Secrets::default();
    swapped.boxes.insert(at(k1, guest), secrets.boxes[&at(k2, guest)].clone());
    // one is told false by whoever opens it, and no other
    let open = |keys: &Keys, secrets: &Secrets, ring: &mut Ring| {
        let (mut found, names) = (Found::default(), s.names(keys, secrets));
        while ring.open(&X, keys, secrets, &names, rests, &mut found) {}
        found
    };
    let of = |k| at(k, guest);
    let new = || { let mut r = Ring::default(); r.act_as(person(5)); r };
    let mut ring = new();
    assert_eq!(open(&Keys::default(), &swapped, &mut ring), Found { boxes: [(of(k1), false)].into(), history: BTreeMap::new() });
    assert_eq!(open(&keys, &secrets, &mut ring), Found { boxes: [(of(k2), true)].into(), history: [(k2, BTreeSet::new())].into() });
    assert!(ring.holds(&X, &k2) && ring.holds(&X, &k1), "by the second's history");
    let mut other = Ring::default();
    other.act_as(person(6));
    assert_eq!(open(&keys, &secrets, &mut other), Found::default());
    // an entry naming another key than it holds, or naming one besides
    for (named, opens) in [(vec![super::key(77)], false), (vec![k1, super::key(77)], false), (vec![k1], true)] {
        let mut lying = keys.clone();
        lying.carries.insert(k2, named.iter().copied().collect());
        let mut ring = new();
        let found = open(&lying, &secrets, &mut ring);
        assert!(ring.holds(&X, &k2) && !ring.holds(&X, &super::key(77)) && ring.holds(&X, &k1) == opens);
        assert_eq!(found.history[&k2], if opens { BTreeSet::new() } else { named.into_iter().collect() });
    }
}

// spec/keys.md §1: what is found false is not there, so it is missing and added again, and a key its entry
// lacks is carried by nothing; a box so read makes no key fail
#[test]
fn what_is_found_false_is_missing() {
    let mut s = Scene::new();
    let guest = Actor::Key(person(5).id());
    let readers = Readers::from([(Actor::Key(person(0).id()), 0), (guest, 0)]);
    let (k1, k2) = (s.rotate(X, &readers, false), s.rotate(X, &readers, false));
    let heard = |untrue: Found| {
        let said = |i: usize, found: Found, old: &[KeyId]| said(commit(i as u8), old, &s.parts[i].1, Some(&s.parts[i].2), s.known(), found);
        crate::world(&BTreeMap::from([(X, std::sync::Arc::new(Heard { said: vec![said(0, Found::default(), &[]), said(1, untrue, &[k1])], ..Heard::default() }))]))
    };
    let owed = |w: &World| missing(w, &Roster { thing: &X, readers: &readers, author_reads: &|_| true, passed: true }, |_| true);
    let w = heard(Found::default());
    assert_eq!((owed(&w), w[&X].tips()), (vec![], BTreeSet::from([k2])));
    let w = heard(Found { boxes: [(at(k2, guest), false)].into(), history: [(k2, BTreeSet::from([k1]))].into() });
    assert_eq!(owed(&w), vec![Seal { key: k2, actor: guest, to: BTreeSet::new() }]);
    assert_eq!((w[&X].current(), w[&X].tips()), (BTreeSet::from([k2]), BTreeSet::from([k1, k2])));
}

// spec/keys.md §7: a key made beside another, or under a commit that is valid no more, is handed on by
// whoever holds it, once
#[test]
fn a_key_nothing_carries_is_added_to_the_history() {
    let mut s = Scene::new();
    let readers = Readers::from([(Actor::Key(person(0).id()), 0), (Actor::Key(person(5).id()), 0)]);
    let k1 = s.rotate(X, &readers, false);
    // a rotation by one who did not hold the first key's secret: it carries nothing
    let mine = std::mem::take(&mut s.ring);
    let k2 = s.rotate(X, &readers, false);
    let theirs = std::mem::replace(&mut s.ring, mine);
    assert!(theirs.holds(&X, &k2) && !s.world[&X].carries(&k2, &k1));
    assert_eq!(s.writer(X).add_history().unwrap(), None, "the current key not held, and the first a tip of its own");
    s.ring = { let mut r = s.opened_by(&person(0)); r.act_as(person(0)); r };
    assert!(s.ring.holds(&X, &k1) && s.ring.holds(&X, &k2));
    // a key with no valid record, under which a held section is sealed
    let gone = std::sync::Arc::make_mut(s.world.get_mut(&X).unwrap()).records.remove(&k1).unwrap();
    s.written.insert(k1);
    let owed = s.writer(X).add_history().unwrap().unwrap();
    assert_eq!(owed.keys.carries[&k2], BTreeSet::from([k1]));
    std::sync::Arc::make_mut(s.world.get_mut(&X).unwrap()).records.insert(k1, gone);
    s.add(X, owed);
    assert_eq!(s.writer(X).add_history().unwrap(), None);
    assert_eq!(unspent(&s.world)[&X], BTreeSet::from([k2]));
    assert!(s.opened_by(&person(5)).holds(&X, &k1));
}

// spec/keys.md §3 joint: a thing actor with two current keys opens what is sealed to it only once it
// holds both
#[test]
fn an_actor_with_two_keys_takes_both() {
    let mut s = Scene::new();
    let (me, member, half) = (Actor::Key(person(0).id()), Actor::Key(person(5).id()), Actor::Key(person(6).id()));
    let a = s.rotate(M, &Readers::from([(me, 0), (member, 0), (half, 0)]), false);
    // made beside it by a writer that knew neither the first nor that `half` was gone from its side
    let first = s.world.remove(&M).unwrap();
    let b = s.rotate(M, &Readers::from([(me, 0), (member, 0)]), false);
    let second = s.world.remove(&M).unwrap();
    let mut both = ThingKeys::clone(&first);
    let ThingKeys { superseded: _, records, boxes, carries, .. } = ThingKeys::clone(&second);
    both.records.extend(records);
    both.boxes.extend(boxes);
    both.carries.extend(carries);
    s.world.insert(M, std::sync::Arc::new(both));
    assert_eq!(s.world[&M].current(), BTreeSet::from([a, b]));
    let k = s.rotate(X, &Readers::from([(Actor::Thing(M), 0)]), false);
    assert!(s.opened_by(&person(5)).holds(&X, &k));
    assert!(!s.opened_by(&person(6)).holds(&X, &k));
}

// the world `granted` and `missing` give one and the same box
#[test]
fn a_grant_and_a_reseal_box_alike() {
    let mut s = Scene::new();
    let me = Actor::Key(person(0).id());
    let own = Readers::from([(me, 0)]);
    s.rotate(M, &own, false);
    s.rotate(X, &own, false);
    let m = Actor::Thing(M);
    let readers = Readers::from([(me, 0), (m, 0)]);
    let roster = Roster { thing: &X, readers: &readers, author_reads: &|_| true, passed: true };
    assert_eq!(granted(&s.world, &X, &m, 0, |_| true), missing(&s.world, &roster, |_| true));
    assert!(granted(&s.world, &X, &Actor::Thing(tid(9)), 0, |_| true).is_empty(), "an actor whose keys are not held");
}
