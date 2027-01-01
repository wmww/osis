//! Real keys, from the writer that makes them to a reader that holds only what is kept.

use super::{Succeeded, succ, actor_view, at, commit, said};
use crate::{Actors, Behind, Earlier, Found, Grants, KeyWriter, Made, Readers, Ring, Said, Seal, SeedSeals, SeedTo, Succeed, ThingKeys, derived_id, due, granted, hide, missing, rest, well_formed};
use osis_base::{ActorId, ActingKey, Gives, KeyId, ActingKeySet, Role, Tid};
use osis_crypto::{ActingSecret, Secret32, SeededRng};
use osis_schema::core_types::{ActorNames, Keys, Secrets, Seeds};
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

const X: Tid = Tid::from_bytes([100; 24]);
/// An actor with things and people behind it.
const F: ActorId = ActorId::from_bytes([101; 32]);

/// Never the zero tid.
fn act(n: u8) -> ActorId {
    super::act(n + 1)
}
/// The one key of actor `act(n)`.
fn secret(n: u8) -> ActingSecret {
    static ALL: OnceLock<Vec<ActingSecret>> = OnceLock::new();
    ALL.get_or_init(|| (0..20).map(|n| ActingSecret::from_seed(&Secret32::from_bytes([n; 32]))).collect())[usize::from(n)].clone()
}
fn ring_of(n: u8) -> Ring {
    let mut r = Ring::default();
    r.act_as(&act(n), secret(n));
    r
}
fn one(key: &ActingKey) -> ActingKeySet {
    ActingKeySet::one(key.clone())
}

/// X's parts as every node holds them, with one writer's ring.
struct Scene {
    parts: Vec<(Vec<KeyId>, Keys, Secrets)>,
    keys: ThingKeys,
    actors: Actors,
    /// Keys that do not count and that a held section names.
    written: BTreeSet<KeyId>,
    ring: Ring,
    rng: SeededRng,
}

impl Scene {
    fn new() -> Scene {
        let actors = (0..12).map(|n| (act(n), Arc::new(actor_view(&one(secret(n).key()), &[], |_| true)))).collect();
        Scene { parts: Vec::new(), keys: ThingKeys::default(), actors, written: BTreeSet::new(), ring: ring_of(0), rng: SeededRng::from_u64(1) }
    }
    fn writer(&mut self) -> KeyWriter<'_> {
        KeyWriter { thing: X, keys: &self.keys, actors: &self.actors, ring: &mut self.ring, earlier: Earlier { written: &self.written, allowed: &|_| true }, rng: &mut self.rng }
    }
    fn said(&self) -> Vec<Said> {
        (0u8..).zip(&self.parts).map(|(i, (old, k, s))| said(commit(i), old, k, Some(s), Found::default())).collect()
    }
    fn add(&mut self, m: Made) {
        assert_eq!(well_formed(&X, &m.supersedes, &m.keys, Some(&m.secrets)), Ok(()));
        self.parts.push((m.supersedes, m.keys, m.secrets));
        self.keys = ThingKeys::of(&self.said(), &self.actors);
    }
    fn rotate(&mut self, readers: &Readers, anew: bool) -> KeyId {
        let (id, made) = self.writer().rotate(readers, anew).unwrap();
        self.add(made);
        id
    }
    fn seals(&mut self, seals: Vec<Seal>) {
        let mut out = Made::default();
        self.writer().seals(&mut out, seals).unwrap();
        self.add(out);
    }
    fn is_due(&self, readers: &Readers) -> bool {
        due(&self.keys, &Grants { readers, rotator_reads: &|_| true }, &self.actors, None).is_some()
    }
    /// What `ring` opens of the parts still kept: those writing at an unspent key.
    fn opened(&self, mut ring: Ring) -> Ring {
        let kept = self.keys.unspent();
        let rests: BTreeMap<KeyId, [u8; 32]> = self.parts.iter().flat_map(|(_, k, _)| k.records.iter().map(|(id, r)| (*id, rest(&X, r)))).collect();
        let parts: Vec<_> = self.parts.iter().filter(|(_, k, s)| written_at(k, s).iter().any(|k| kept.contains(k))).collect();
        let mut found = vec![Found::default(); parts.len()];
        while parts.iter().zip(&mut found).any(|((_, k, s), f)| ring.open(&X, k, s, |id| rests.get(id).filter(|_| kept.contains(id)).copied(), f)) {}
        assert!(found.iter().all(|f| f.seals.values().all(|b| *b) && f.history.values().all(BTreeSet::is_empty)), "an honest part's word holds");
        ring
    }
}

/// The keys a part writes at.
fn written_at(k: &Keys, s: &Secrets) -> BTreeSet<KeyId> {
    k.records.keys().chain(s.seals.keys().map(|b| &b.key)).chain(s.history.keys()).copied().collect()
}

// spec/keys.md §9; Growth: after any run of rotations, grants with and without history, and revokes,
// every reader opens, from the kept keys alone, exactly the keys made under a floor of its own or above,
// and nothing kept but the tips carries anything
proptest! {
    #[test]
    fn the_kept_keys_give_all_a_reader_may_read(steps in proptest::collection::vec((0u8..4, 1u8..8), 1..14)) {
        let mut s = Scene::new();
        let mut readers = Readers::from([(act(0), 0)]);
        // granted once each: one revoked and granted again opens what it did before
        let mut granted_once = readers.keys().copied().collect::<BTreeSet<_>>();
        // per key made: its floor
        let mut made = vec![(s.rotate(&readers, false), 0)];
        for (step, n) in steps {
            let who = act(n);
            let floor_of = |s: &Scene, k: &KeyId| s.keys.records[k].floor;
            match step {
                // granted with history: every tip sealed to it, as it would be by a re-seal
                0 if granted_once.insert(who) => {
                    let seals = granted(&s.keys, &s.actors, &who, 0, |k| s.ring.holds(&X, k));
                    readers.insert(who, 0);
                    prop_assert_eq!(&seals, &missing(&s.keys, &readers, &s.actors, |k| s.ring.holds(&X, k)), "a grant and a re-seal seal alike");
                    s.seals(seals);
                }
                1 if granted_once.insert(who) => {
                    let n = made.len() as u64 + 1;
                    readers.insert(who, n);
                    let k = s.rotate(&readers, true);
                    prop_assert_eq!(s.keys.records[&k].n, n);
                    made.push((k, n));
                }
                2 => {
                    readers.remove(&who);
                    let k = s.rotate(&readers, false);
                    let f = floor_of(&s, &k);
                    prop_assert_eq!(f, *readers.values().max().unwrap());
                    made.push((k, f));
                }
                _ => {
                    let k = s.rotate(&readers, false);
                    let f = floor_of(&s, &k);
                    made.push((k, f));
                }
            }
            // a floor leaves readers of a lesser one without a way past it until the tips are re-sealed
            let owed = missing(&s.keys, &readers, &s.actors, |k| s.ring.holds(&X, k));
            if !owed.is_empty() {
                s.seals(owed);
            }
        }
        for (a, floor) in &readers {
            let ring = s.opened(ring_of(a.as_bytes()[0] - 1));
            for (k, f) in &made {
                prop_assert_eq!(ring.holds(&X, k), f >= floor, "floor {} at a key of floor {}", floor, f);
                prop_assert!(ring.roles(&X, k).is_some() || !ring.holds(&X, k));
            }
        }
        let kept = s.keys.unspent();
        let carried: usize = s.keys.carries.iter().filter(|(k, _)| kept.contains(k)).map(|(_, c)| c.len()).sum();
        prop_assert!(carried <= made.len() * kept.len().min(2), "history is linear in the rotations: {} of {} keys, {} kept", carried, made.len(), kept.len());
    }
}

// spec/keys.md §2: a thing read through its mint admin alone has a key per key of it for read; a grant
// records the newest with what the grant's author holds, the grantee reads what was written before, and a succession of
// the mint admin makes a rotation due
#[test]
fn a_derived_key_becomes_an_ordinary_one() {
    let mut s = Scene::new();
    let (guest, f1, f2) = (act(5), secret(12), secret(13));
    let next = |n: u8, by: &ActingSecret, k: &ActingSecret| Succeeded { id: succ(n), by: vec![by.id()], gives: Gives::Admin(one(k.key())) };
    let first = next(1, &f1, &f2);
    s.actors.insert(F, Arc::new(actor_view(&one(f1.key()), std::slice::from_ref(&first), |_| true)));
    [&f1, &f2].into_iter().for_each(|k| s.ring.act_as(&F, k.clone()));
    let (d1, d2) = (s.ring.derive(&X, &F, &f1.id()).unwrap(), s.ring.derive(&X, &F, &f2.id()).unwrap());
    assert_ne!(d1, d2);
    assert_eq!(derived_id(&X, &f2.id(), &s.ring.key(&X, &d2).unwrap().check(&X)), d2);
    let mut out = Made::default();
    assert_eq!(s.writer().freeze(&mut out, &F, &f2.id()).unwrap(), d2, "the name it had");
    // the keys by which its author then seals to the grantee
    let after = ThingKeys::of(&[said(commit(90), &[], &out.keys, Some(&out.secrets), Found::default())], &s.actors);
    let seals = granted(&after, &s.actors, &guest, 0, |k| s.ring.holds(&X, k));
    s.writer().seals(&mut out, seals).unwrap();
    assert!(!crate::needs_write(&out.keys, &out.secrets.seals.keys().copied().collect(), &out.secrets.history.keys().copied().collect(), &BTreeSet::from([guest]), Some(F)), "a grant is all it takes");
    s.add(out);
    let reads = s.opened(ring_of(5));
    assert!(reads.holds(&X, &d1) && reads.holds(&X, &d2));
    let readers = Readers::from([(F, 0), (guest, 0)]);
    assert!(!s.is_due(&readers));
    let f3 = secret(14);
    s.actors.insert(F, Arc::new(actor_view(&one(f1.key()), &[first, next(2, &f2, &f3)], |_| true)));
    assert!(s.is_due(&readers));
    let k = s.rotate(&readers, false);
    assert!(!s.is_due(&readers));
    let reads = s.opened(ring_of(5));
    assert!(reads.holds(&X, &d1) && reads.holds(&X, &k));
}

// spec/keys.md §3, §7: nothing false enters a ring: a seal or a history entry holding another secret than
// its key's gives nothing, whoever wrote it, and the true one beside it is still taken
#[test]
fn a_false_secret_is_not_taken() {
    let mut s = Scene::new();
    let guest = act(5);
    let readers = Readers::from([(act(0), 0), (guest, 0)]);
    let (k1, k2) = (s.rotate(&readers, false), s.rotate(&readers, false));
    let (_, keys, secrets) = s.parts[1].clone();
    let rests = |id: &KeyId| s.parts.iter().find_map(|(_, k, _)| k.records.get(id)).map(|r| rest(&X, r));
    // the second key's seal, put where the first one's goes
    let of = |k| at(k, guest);
    let swapped = Secrets { seals: [(of(k1), secrets.seals[&of(k2)].clone())].into(), ..Secrets::default() };
    let named = Keys { sealed_to: [(of(k1), [secret(5).id()].into())].into(), ..Keys::default() };
    // one is told false by whoever opens it, and no other
    let open = |keys: &Keys, secrets: &Secrets, ring: &mut Ring| {
        let mut found = Found::default();
        while ring.open(&X, keys, secrets, rests, &mut found) {}
        found
    };
    let mut ring = ring_of(5);
    assert_eq!(open(&named, &swapped, &mut ring), Found { seals: [(of(k1), false)].into(), history: BTreeMap::new() });
    assert_eq!(open(&keys, &secrets, &mut ring), Found { seals: [(of(k2), true)].into(), history: [(k2, BTreeSet::new())].into() });
    assert!(ring.holds(&X, &k2) && ring.holds(&X, &k1), "by the second's history");
    assert_eq!(open(&keys, &secrets, &mut ring_of(6)), Found::default());
    // an entry naming another key than it holds, or naming one besides
    for (named, opens) in [(vec![super::key(77)], false), (vec![k1, super::key(77)], false), (vec![k1], true)] {
        let mut lying = keys.clone();
        lying.carries.insert(k2, named.iter().copied().collect());
        let mut ring = ring_of(5);
        let found = open(&lying, &secrets, &mut ring);
        assert!(ring.holds(&X, &k2) && !ring.holds(&X, &super::key(77)) && ring.holds(&X, &k1) == opens);
        assert_eq!(found.history[&k2], if opens { BTreeSet::new() } else { named.into_iter().collect() });
    }
}

// spec/keys.md §14 There: what is found false is not there, so it is missing and added again, and a key its entry
// lacks is carried by nothing; a seal so read makes no key fail
#[test]
fn what_is_found_false_is_missing() {
    let mut s = Scene::new();
    let guest = act(5);
    let readers = Readers::from([(act(0), 0), (guest, 0)]);
    let (k1, k2) = (s.rotate(&readers, false), s.rotate(&readers, false));
    let owed = |t: &ThingKeys| missing(t, &readers, &s.actors, |_| true);
    assert_eq!((owed(&s.keys), s.keys.tips()), (vec![], BTreeSet::from([k2])));
    let mut heard = s.said();
    let (old, keys, secrets) = &s.parts[1];
    heard[1] = said(commit(1), old, keys, Some(secrets), Found { seals: [(at(k2, guest), false)].into(), history: [(k2, BTreeSet::from([k1]))].into() });
    let t = ThingKeys::of(&heard, &s.actors);
    assert_eq!(owed(&t), vec![Seal { key: k2, actor: guest, to: [secret(5).id()].into() }]);
    assert_eq!((t.current(), t.tips()), (BTreeSet::from([k2]), BTreeSet::from([k1, k2])));
}

// spec/keys.md §7: a key made beside another, or under a commit that is valid no more, is handed on by
// whoever holds it, once; one on the other side of a fork of an actor's keys is not
#[test]
fn a_key_nothing_carries_is_added_to_the_history() {
    let mut s = Scene::new();
    let readers = Readers::from([(act(0), 0), (act(5), 0)]);
    let k1 = s.rotate(&readers, false);
    // a rotation by one who did not hold the first key's secret: it carries nothing
    let mine = std::mem::replace(&mut s.ring, ring_of(0));
    let k2 = s.rotate(&readers, false);
    let theirs = std::mem::replace(&mut s.ring, mine);
    assert!(theirs.holds(&X, &k2) && !s.keys.carries(&k2, &k1));
    assert_eq!(s.writer().add_history().unwrap(), None, "the current key not held, and the first a tip of its own");
    s.ring = s.opened(ring_of(0));
    assert!(s.ring.holds(&X, &k1) && s.ring.holds(&X, &k2));
    // a key with no valid record, under which a held section is sealed
    let gone = s.keys.records.remove(&k1).unwrap();
    s.written.insert(k1);
    s.keys.astray.insert(k1);
    assert_eq!(s.writer().add_history().unwrap(), None);
    s.keys.astray.clear();
    let owed = s.writer().add_history().unwrap().unwrap();
    assert_eq!(owed.keys.carries[&k2], BTreeSet::from([k1]));
    s.keys.records.insert(k1, gone);
    s.add(owed);
    assert_eq!(s.writer().add_history().unwrap(), None);
    assert_eq!(s.keys.unspent(), BTreeSet::from([k2]));
    assert!(s.opened(ring_of(5)).holds(&X, &k1));
}

/// F with its first set, the seeds of it sealed on the thing behind it to admin 0, writer 5 and reader 6.
struct Account {
    first: ActingKeySet,
    successions: Vec<Succeeded>,
    roles: BTreeMap<ActorId, Role>,
    actors: Actors,
    parts: Vec<Seeds>,
    /// Of each of 0, 5, 6, 7.
    rings: BTreeMap<u8, Ring>,
}

impl Account {
    fn new(rng: &mut SeededRng) -> Account {
        let [a, w, r] = [15, 16, 17].map(secret);
        let first = ActingKeySet { admin: a.key().clone(), write: Some(w.key().clone()), read: Some(r.key().clone()) };
        let mut out = Account { first, successions: Vec::new(), roles: [(act(0), Role::Admin), (act(5), Role::Write), (act(6), Role::Read)].into(), actors: Scene::new().actors, parts: Vec::new(), rings: [0, 5, 6, 7].map(|n| (n, ring_of(n))).into() };
        out.view();
        [a, w, r].into_iter().for_each(|k| out.rings.get_mut(&0).unwrap().act_as(&F, k));
        out.reseal(0, rng);
        out
    }
    fn view(&mut self) {
        self.actors.insert(F, Arc::new(actor_view(&self.first, &self.successions, |_| true)));
    }
    fn held(&self) -> SeedSeals {
        let mut held = SeedSeals::new();
        for (id, s) in self.parts.iter().flat_map(|p| &p.seals) {
            Arc::make_mut(held.entry(id.of).or_default()).entry(id.key).or_default().insert((id.to, s.keys.clone()));
        }
        held
    }
    fn with<T>(&self, by: u8, f: impl FnOnce(&Behind, &Ring) -> T) -> T {
        f(&Behind { actor: &F, roles: &self.roles, seeds: &self.held(), actors: &self.actors, unread: &BTreeSet::new() }, &self.rings[&by])
    }
    fn is_due(&self, by: u8) -> Vec<Role> {
        self.with(by, |b, r| b.dues(|_| false, |k| r.secret(&F, k).is_some(), |a, to| to.iter().all(|k| r.secret(a, k).is_some()))).into_keys().map(|k| self.actors[&F].level(&k).unwrap()).collect::<BTreeSet<_>>().into_iter().collect()
    }
    /// `by` adds the seals it can; everybody opens what they can.
    fn reseal(&mut self, by: u8, rng: &mut SeededRng) -> Vec<SeedTo> {
        let (part, added) = self.with(by, |b, r| {
            let mut out = Seeds::default();
            let more = b.missing(&BTreeMap::new(), |k| r.secret(&F, k).is_some());
            more.iter().for_each(|s| b.seal(&mut out, r, s.clone(), rng).unwrap());
            (out, more)
        });
        self.take(part);
        added
    }
    fn take(&mut self, part: Seeds) {
        self.parts.push(part);
        for r in self.rings.values_mut() {
            while self.parts.iter().any(|p| r.open_seeds(p, |a, k| self.actors[a].key(k).is_some())) {}
        }
    }
    /// Of all it holds of the current sets; `again`: the read key alone.
    fn replace(&mut self, by: u8, level: Role, again: bool, rng: &mut SeededRng) {
        let mut ring = self.rings[&by].clone();
        let keys = self.actors[&F].current(level).clone();
        let s = Succeed { level, names: BTreeSet::new(), puts_out: BTreeSet::new(), again: keys.first().copied().filter(|_| again), by: keys };
        let made = self.with(by, |b, _| b.replace(&s, &mut ring, rng)).unwrap();
        self.rings.insert(by, ring);
        self.successions.push(Succeeded { id: succ(self.successions.len() as u8), by: made.by.by().keys().to_vec(), gives: made.gives });
        self.view();
        self.take(made.seeds);
    }
    /// The levels at which `n` holds every current key.
    fn acts(&self, n: u8) -> Vec<Role> {
        crate::LEVELS.into_iter().filter(|l| !self.actors[&F].current(*l).is_empty() && self.actors[&F].current(*l).iter().all(|k| self.rings[&n].secret(&F, k).is_some())).collect()
    }
}

// spec/actors.md §7, §8: those behind an actor act by it at the level of their role; whoever is revoked, or lowered, does no
// more once the keys that made due are replaced, by a writer from write down; who joins has the past read keys too
#[test]
fn an_actors_seeds_reach_whom_the_grants_name() {
    let rng = &mut SeededRng::from_u64(3);
    let mut a = Account::new(rng);
    let all = |a: &Account| [0, 5, 6, 7].map(|n| a.acts(n).len());
    assert_eq!((all(&a), a.is_due(0)), ([3, 2, 1, 0], vec![]));
    // the reader is revoked, and a writer replaces what is due
    a.roles.remove(&act(6));
    assert_eq!((a.is_due(0), a.is_due(5)), (vec![Role::Read], vec![Role::Read]));
    let write = a.actors[&F].current(Role::Write).clone();
    a.replace(5, Role::Write, true, rng);
    assert_eq!((all(&a), a.is_due(0), &write), ([3, 2, 0, 0], vec![], a.actors[&F].current(Role::Write)), "the read key alone");
    // the writer is, which takes an admin only for the admin key
    a.roles.remove(&act(5));
    assert_eq!(a.is_due(0), [Role::Read, Role::Write]);
    a.replace(0, Role::Write, false, rng);
    assert_eq!(all(&a), [3, 0, 0, 0]);
    // one joins: with the seals it lacks, and the earlier read keys, it has what the actor could read
    a.roles.insert(act(7), Role::Read);
    assert_eq!(a.reseal(0, rng).len(), 1);
    assert_eq!(all(&a), [3, 0, 0, 1]);
    let on: BTreeSet<_> = a.rings[&0].secrets(&F).map(ActingSecret::id).collect();
    let earlier = a.with(0, |b, r| b.earlier(r, &on, &BTreeSet::new()));
    assert_eq!(earlier.len(), 2, "those for read alone");
    assert!(a.with(0, |b, r| b.earlier(r, &on, &earlier.keys().map(|n| n.key).collect())).is_empty(), "each once");
    assert!(a.with(0, |b, r| b.earlier(r, &BTreeSet::new(), &BTreeSet::new())).is_empty(), "of none off the lines");
    a.take(Seeds { earlier: earlier.clone(), ..Seeds::default() });
    assert!(earlier.keys().all(|n| a.rings[&7].secret(&F, &n.key).is_some()));
    // no false seed is taken, and none of a key the actor never had
    let mut ring = ring_of(7);
    let (name, _) = earlier.first_key_value().unwrap();
    let lie = Seeds { earlier: [(*name, [9; 32])].into(), ..Seeds::default() };
    assert!(!ring.open_seeds(&lie, |_, _| true) && !ring.open_seeds(&Seeds { earlier, ..Seeds::default() }, |_, _| false));
}

// spec/actors.md §8: an admin is revoked by one who goes away. A writer replaces what it may, once, and the admin key stays
// due until an admin comes
#[test]
fn a_writer_leaves_the_admin_key_to_an_admin() {
    let rng = &mut SeededRng::from_u64(5);
    let mut a = Account::new(rng);
    a.roles.insert(act(7), Role::Admin);
    a.reseal(0, rng);
    a.roles.remove(&act(0));
    assert_eq!(a.is_due(5), [Role::Read, Role::Write, Role::Admin]);
    a.replace(5, Role::Write, false, rng);
    assert_eq!((a.is_due(5), a.acts(0)), (vec![Role::Admin], vec![Role::Admin]));
    a.replace(7, Role::Admin, false, rng);
    assert_eq!((a.is_due(7), [0, 5, 6, 7].map(|n| a.acts(n).len())), (vec![], [0, 2, 1, 3]));
}

// spec/actors.md §8: successions made apart each shut one out; the next is signed with a key of both, and shuts out both. A
// thing's key sealed to both at once opens to who has both alone
#[test]
fn rivals_are_joined_by_who_holds_both() {
    let rng = &mut SeededRng::from_u64(4);
    let mut a = Account::new(rng);
    a.roles = [0, 5, 6, 7].map(|n| (act(n), Role::Admin)).into();
    a.reseal(0, rng);
    let before = a.rings.clone();
    // 0 revokes 6 while 5 revokes 7
    let (mut left, mut right) = (a.successions.clone(), Vec::new());
    for (by, out, to) in [(0, 6, &mut left), (5, 7, &mut right)] {
        let mut side = Account { first: a.first.clone(), successions: Vec::new(), roles: a.roles.clone(), actors: a.actors.clone(), parts: a.parts.clone(), rings: before.clone() };
        side.roles.remove(&act(out));
        side.replace(by, Role::Admin, false, rng);
        *to = side.successions;
        to[0].id = succ(by);
        a.parts.push(side.parts.pop().unwrap());
        a.rings.insert(by, side.rings[&by].clone());
    }
    a.successions = [left, right].concat();
    a.view();
    a.roles = [0, 5].map(|n| (act(n), Role::Admin)).into();
    a.take(Seeds::default());
    assert_eq!([0, 5, 6, 7].map(|n| a.acts(n).len()), [3, 3, 0, 0], "6 and 7 have one side's each");
    let mut s = Scene { actors: a.actors.clone(), ..Scene::new() };
    let k = s.rotate(&Readers::from([(F, 0)]), false);
    assert_eq!([0, 5, 6, 7].map(|n| s.opened(a.rings[&n].clone()).holds(&X, &k)), [true, true, false, false]);
    assert_eq!(a.is_due(0), [Role::Read, Role::Write, Role::Admin]);
    a.replace(0, Role::Admin, false, rng);
    assert_eq!((a.successions[2].by.len(), a.actors[&F].current(Role::Admin).len(), a.is_due(5)), (2, 1, vec![]));
    assert_eq!([0, 5, 6, 7].map(|n| a.acts(n).len()), [3, 3, 0, 0]);
}

// spec/wire.md §7 `actor.0`, `seeds.0`: what is hidden opens under the key named, as a value of its aspect alone
#[test]
fn hidden_values_open_by_the_things_keys() {
    let mut s = Scene::new();
    let k = s.rotate(&Readers::from([(act(0), 0)]), false);
    let names = ActorNames::from([(F, [1; 32])]);
    let hidden = hide(&s.ring, &X, "actor.0", &k, &names, &mut s.rng).unwrap();
    assert_eq!(s.opened(ring_of(0)).open_hidden::<ActorNames>(&X, "actor.0", &hidden), vec![names]);
    assert!(s.ring.open_hidden::<ActorNames>(&X, "seeds.0", &hidden).is_empty());
    assert!(s.ring.open_hidden::<Seeds>(&X, "actor.0", &hidden).is_empty(), "no value of the type");
    assert!(ring_of(5).open_hidden::<ActorNames>(&X, "actor.0", &hidden).is_empty());
}
