//! The seeds of an actor F's keys, as they stand on the thing A behind it (spec/actors.md §7, §8): whom each is sealed to,
//! when keys are due, and what replaces them.

use crate::actors::{Actors, LEVELS, Stands, stand};
use crate::held::SealedTo;
use crate::{Error, Ring};
use osis_base::{ActorId, ActorKey, ActorKeyId, Gives, LevelKeys, Role, Tid};
use osis_crypto::{ActorSecret, CryptoRng, KemPublicKey, SealSlot, Secret32, ActingKeys, make_seal};
use osis_schema::core_types::{ActorNames, SeedId, SeedName, SeedSeal, Seeds};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The seals of seeds a node holds, by actor and key of it, from its things' `seeds.0` and from what successions tell.
pub type SeedSeals = BTreeMap<ActorId, Arc<SealsOf>>;
/// Those of one actor's keys.
pub type SealsOf = BTreeMap<ActorKeyId, BTreeSet<SealedTo>>;

/// Adds what a part says to `held`, whose author has `role` on the thing: a seal of a seed of a greater level is as absent, as is one of a
/// key its actor is not known to have.
pub fn take_seeds(held: &mut SeedSeals, seeds: &Seeds, actors: &Actors, role: Role) {
    let may = |id: &SeedId| actors.get(&id.of).and_then(|a| a.level(&id.key)).is_some_and(|l| l <= role);
    for (id, s) in seeds.seals.iter().filter(|(id, _)| may(id)) {
        Arc::make_mut(held.entry(id.of).or_default()).entry(id.key).or_default().insert((id.to, s.keys.clone()));
    }
}

/// The actors that `names`, a value of `thing`'s `actor.0`, names truly: those whose creation record, which `of` gives the commitment
/// of, is committed to `thing`. Invariant: so nobody makes a thing of their own that of an actor somebody else minted, and with it
/// judges as one behind it.
pub fn actors_named<'a>(thing: &Tid, names: &ActorNames, of: impl Fn(&ActorId) -> Option<&'a [u8; 32]>) -> BTreeSet<ActorId> {
    names.iter().filter(|(f, opener)| of(f) == Some(&osis_crypto::actor_of(thing, opener))).map(|(f, _)| *f).collect()
}

/// An actor F, as those behind it judge its keys.
#[derive(Clone, Copy)]
pub struct Behind<'a> {
    pub actor: &'a ActorId,
    /// The role each actor has on the thing behind F, those of read and above.
    pub roles: &'a BTreeMap<ActorId, Role>,
    /// Of F, and of each actor the keys these are sealed to lead back to.
    pub seeds: &'a SeedSeals,
    /// Of F and of each actor in `roles`.
    pub actors: &'a Actors,
    /// The current keys of other actors that the judging node is behind too, of which it holds no seal: what tells these has not come,
    /// so where such a key leads is not known.
    pub unread: &'a BTreeSet<(ActorId, ActorKeyId)>,
}

/// Why keys of an actor are due.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeedWhy {
    /// The seed is sealed to an actor without the role, or to a key of it that was replaced.
    NotAsked(ActorId),
    /// Who made it is out.
    InnerAuthor,
    /// An actor that is to have the seed, whose keys the judging node holds, and which gives it none: this holds only after a complete
    /// pass.
    Absent(ActorId),
}

/// A seal of a seed to write: of key `key` of F, to `actor`, sealed to `to`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SeedTo {
    pub key: ActorKeyId,
    pub actor: ActorId,
    pub to: BTreeSet<ActorKeyId>,
}

/// New keys of an actor.
#[derive(Clone, Debug)]
pub struct Replacing {
    pub gives: Gives,
    /// With a key of each set held at its level: what the commit is signed by, and so what it replaces.
    pub by: ActingKeys,
    pub seeds: Seeds,
    pub secrets: Vec<ActorSecret>,
}

impl Behind<'_> {
    /// F's current keys with the greatest level each is of now.
    fn keys(&self) -> BTreeMap<ActorKeyId, Role> {
        let view = self.actors.get(self.actor);
        LEVELS.into_iter().rev().flat_map(|l| view.into_iter().flat_map(move |v| v.current(l)).map(move |k| (*k, l))).collect()
    }
    fn asked(&self, level: Role) -> impl Iterator<Item = &ActorId> {
        self.roles.iter().filter(move |(_, r)| **r >= level).map(|x| x.0)
    }
    fn seals(&self, key: &ActorKeyId) -> impl Iterator<Item = &SealedTo> {
        self.seeds.get(self.actor).and_then(|s| s.get(key)).into_iter().flatten()
    }
    /// Whether `actor` has a seal of `key`, one to a rival's keys that the node does not go by being none.
    fn sealed(&self, key: &ActorKeyId, level: Role, actor: &ActorId) -> bool {
        self.seals(key).any(|(a, to)| a == actor && stand(self.actors, a, level, to) != Stands::Astray)
    }

    /// Each level at which a current key of F is itself due (spec/actors.md §8), with why: whoever replaces one replaces those
    /// below with it, and one who may not leaves it to who may. `inner_author_out`: whether who made a key is out; `opens`: whether the
    /// node holds a seed; `mine`: whether it holds these keys of an actor, by which it would open a seal.
    ///
    /// Invariant: that another lacks a seal is no reason, as one let in without history does not see those from before.
    /// Invariant: a seal to a rival's keys that the node does not go by makes nothing due, or the two sides of a fork of
    /// one actor's keys would replace the keys of another without end.
    pub fn dues(&self, inner_author_out: impl Fn(&ActorKeyId) -> bool, opens: impl Fn(&ActorKeyId) -> bool, mine: impl Fn(&ActorId, &BTreeSet<ActorKeyId>) -> bool) -> BTreeMap<Role, SeedWhy> {
        let why = |k: &ActorKeyId, level: Role| {
            let bad = |(a, to): &&SealedTo| self.roles.get(a).is_none_or(|r| *r < level) || stand(self.actors, a, level, to) == Stands::Replaced;
            if let Some((a, _)) = self.seals(k).find(bad) {
                return Some(SeedWhy::NotAsked(*a));
            }
            if inner_author_out(k) {
                return Some(SeedWhy::InnerAuthor);
            }
            let absent = self.asked(level).find(|a| !opens(k) && self.sealing(level, a, self.behind(k)).is_some_and(|to| mine(a, &to)));
            absent.map(|a| SeedWhy::Absent(*a))
        };
        self.keys().iter().filter_map(|(k, l)| Some((*l, why(k, *l)?))).collect()
    }

    /// The seals that the grants ask for and that are absent, of each seed `opens` says the node holds, but for
    /// those of the levels `due`.
    pub fn missing(&self, due: &BTreeMap<Role, SeedWhy>, opens: impl Fn(&ActorKeyId) -> bool) -> Vec<SeedTo> {
        let mut out = Vec::new();
        for (k, level) in self.keys().iter().filter(|(k, l)| !due.contains_key(l) && opens(k)) {
            let lacks = self.asked(*level).filter(|a| !self.sealed(k, *level, a));
            out.extend(lacks.filter_map(|a| Some(SeedTo { key: *k, actor: *a, to: self.sealing(*level, a, self.behind(k))? })));
        }
        out
    }

    /// The keys of F that whoever is given the seed of its current key `k` must not lead back to: the replaced ones, and those that
    /// came with it.
    fn behind(&self, k: &ActorKeyId) -> impl Fn(&ActorKeyId) -> bool {
        move |j| self.actors.get(self.actor).is_some_and(|v| v.old(j) || v.with(k, j))
    }

    /// The keys a seed of `level` is sealed to for `actor`, `old` those of F it must not lead back to: every valid current one
    /// of that level. None where it has none, or is **left out**: its keys lead back to one of `old`.
    ///
    /// Invariant: so of two things with roles on each other neither gives a new seed to keys that a party revoked from the
    /// other still opens, and each is replaced once.
    fn sealing(&self, level: Role, actor: &ActorId, old: impl Fn(&ActorKeyId) -> bool) -> Option<BTreeSet<ActorKeyId>> {
        let to = self.actors.get(actor)?.sealed_to(level);
        (!to.is_empty() && !self.leads_back(actor, &to, old)).then_some(to)
    }

    /// Whether whoever opens one of F's keys that are `old` opens `keys` of `actor` by the seals held, or may, some being `unread`.
    fn leads_back(&self, actor: &ActorId, keys: &BTreeSet<ActorKeyId>, old: impl Fn(&ActorKeyId) -> bool) -> bool {
        let mut seen: BTreeSet<(ActorId, ActorKeyId)> = BTreeSet::new();
        let mut go: Vec<(ActorId, ActorKeyId)> = keys.iter().map(|k| (*actor, *k)).collect();
        while let Some((a, k)) = go.pop() {
            if a == *self.actor && old(&k) || self.unread.contains(&(a, k)) {
                return true;
            }
            if seen.insert((a, k)) {
                let seals = self.seeds.get(&a).and_then(|s| s.get(&k)).into_iter().flatten();
                go.extend(seals.flat_map(|(a, to)| to.iter().map(|k| (*a, *k))));
            }
        }
        false
    }

    /// Whom new keys of F are sealed to at `level`: every key held of F is old.
    pub fn planned(&self, level: Role) -> Vec<SealedTo> {
        self.asked(level).filter_map(|a| Some((*a, self.sealing(level, a, |_| true)?))).collect()
    }

    /// The keys that sign a succession at `level` (admin: a whole one, else a lower one), of those `ring` holds: of each set the
    /// node goes by, and of each rival it does not. `None`: not of every set it goes by.
    pub fn acting_keys(&self, level: Role, ring: &Ring) -> Option<ActingKeys> {
        let level = level.max(Role::Write);
        let view = self.actors.get(self.actor)?;
        let current = view.current(level).iter().map(|k| ring.secret(self.actor, k)).collect::<Option<Vec<_>>>()?;
        let astray = view.astray(level).iter().filter_map(|k| ring.secret(self.actor, k));
        if current.is_empty() {
            return None;
        }
        ActingKeys::new(*self.actor, current.into_iter().chain(astray).cloned())
    }

    /// New keys at `level` and below, each of a fresh seed, sealed to those who have the role. They are in the ring after.
    pub fn replace(&self, level: Role, ring: &mut Ring, rng: &mut dyn CryptoRng) -> Result<Replacing, Error> {
        let by = self.acting_keys(level, ring).ok_or(Error::Unable("a key of the actor not held"))?;
        let mut fresh = || ActorSecret::from_seed(&Secret32::random(rng));
        let (write, read) = (fresh(), fresh());
        let admin = (level == Role::Admin).then(&mut fresh);
        let (w, r) = (write.key().clone(), read.key().clone());
        let gives = match &admin {
            Some(a) => Gives::Whole(LevelKeys { admin: a.key().clone(), write: Some(w), read: Some(r) }),
            None => Gives::Lower { write: w, read: Some(r) },
        };
        let secrets: Vec<(Role, ActorSecret)> = admin.map(|a| (Role::Admin, a)).into_iter().chain([(Role::Write, write), (Role::Read, read)]).collect();
        let mut seeds = Seeds::default();
        for (l, s) in &secrets {
            ring.act_as(self.actor, s.clone());
            for (actor, to) in self.planned(*l) {
                self.seal(&mut seeds, ring, SeedTo { key: s.id(), actor, to }, rng)?;
            }
        }
        Ok(Replacing { gives, by, seeds, secrets: secrets.into_iter().map(|x| x.1).collect() })
    }

    /// Adds the seal `s` to `out`, of a seed `ring` holds.
    pub fn seal(&self, out: &mut Seeds, ring: &Ring, s: SeedTo, rng: &mut dyn CryptoRng) -> Result<(), Error> {
        let secret = ring.secret(self.actor, &s.key).ok_or(Error::Unable("a seed not held"))?;
        let to: Vec<ActorKeyId> = s.to.iter().copied().collect();
        let kems = kems(self.actors, &s.actor, &to)?;
        let slot = SealSlot { of: self.actor.as_bytes(), key: &s.key.0, actor: &s.actor, to: &to };
        let sealed = make_seal(&slot, &kems.iter().collect::<Vec<_>>(), secret.seed(), rng)?;
        out.seals.insert(SeedId { of: *self.actor, key: s.key, to: s.actor }, SeedSeal { keys: s.to, sealed });
        Ok(())
    }

    /// The seeds `ring` holds of F's replaced keys for read alone, but for those `kept` on the thing already
    /// (spec/actors.md §7): what whoever joins the thing reads the past of F by.
    pub fn earlier(&self, ring: &Ring, kept: &BTreeSet<ActorKeyId>) -> BTreeMap<SeedName, [u8; 32]> {
        let Some(view) = self.actors.get(self.actor) else { return BTreeMap::new() };
        let old = ring.secrets(self.actor).filter(|s| !kept.contains(&s.id()) && view.old(&s.id()) && view.for_read(&s.id()));
        old.map(|s| (SeedName { of: *self.actor, key: s.id() }, *s.seed().expose())).collect()
    }
}

/// The sealing keys of `actor` that `to` names.
pub(crate) fn kems(actors: &Actors, actor: &ActorId, to: &[ActorKeyId]) -> Result<Vec<KemPublicKey>, Error> {
    let of = |k| actors.get(actor).and_then(|a| a.key(k)).map(ActorKey::kem).ok_or(Error::Unable("an actor's key not known"));
    to.iter().map(|k| Ok(KemPublicKey::from_slice(of(k)?)?)).collect()
}
