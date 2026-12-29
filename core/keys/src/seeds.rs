//! The seeds of an actor F's keys, as they stand on the thing A behind it (spec/actors.md §7, §8): whom each is sealed to,
//! when keys are due, and what replaces them.

use crate::actors::{Actors, LEVELS, Stands, stand};
use crate::held::SealedTo;
use crate::{Error, Ring};
use osis_base::{ActorId, ActorKey, ActorKeyId, Gives, LevelKeys, Role, SuccessionId, Tid, Ts};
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

/// Who made a set of F's keys, as a node behind F has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetAuthor {
    /// It is the first.
    First,
    In { mine: bool },
    /// `may`: on some side it is in (spec/validity.md §5.3).
    Out { mine: bool, may: bool },
    /// What tells it has not come.
    Unknown,
}

/// An end of F's keys (spec/actors.md §3.1).
#[derive(Clone, Debug)]
pub struct End {
    pub set: SuccessionId,
    /// The whole set it is of, itself where it is one.
    pub whole: SuccessionId,
    /// By level, admin first.
    pub keys: [ActorKeyId; 3],
    /// Whether the node comes to it.
    pub own: bool,
    pub author: SetAuthor,
    pub whole_author: SetAuthor,
    /// When it and its whole one were made.
    pub made: Ts,
    pub whole_made: Ts,
}

impl End {
    fn key(&self, level: Role) -> ActorKeyId {
        let [a, w, r] = self.keys;
        match level {
            Role::Admin => a,
            Role::Write => w,
            Role::Read | Role::Sync => r,
        }
    }
    /// Whether people known to be in made it and the whole one it is of.
    pub fn is_in(&self) -> bool {
        let is = |m| matches!(m, SetAuthor::First | SetAuthor::In { .. });
        is(self.author) && is(self.whole_author)
    }
    /// Whether somebody known to be out made one of them.
    pub fn is_out(&self) -> bool {
        [self.author, self.whole_author].iter().any(|m| matches!(m, SetAuthor::Out { .. }))
    }
}

/// A succession to make (spec/actors.md §8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succeed {
    /// Admin: a whole one, else a lower one.
    pub level: Role,
    pub names: BTreeSet<SuccessionId>,
    pub puts_out: BTreeSet<SuccessionId>,
    /// The keys of the sets it names that sign it.
    pub by: BTreeSet<ActorKeyId>,
    /// It gives this write key again: the read key alone is due.
    pub again: Option<ActorKeyId>,
}

/// The successions to make for `ends`, `due` telling which keys are and `holds` which the node holds, that has `role` on the thing
/// behind F: the read key alone where that alone is due; else a whole one of all it may, or a lower one in each whole set.
pub fn successions(ends: &[End], role: Role, due: impl Fn(&ActorKeyId) -> bool, holds: impl Fn(&ActorKeyId) -> bool) -> Vec<Succeed> {
    let of = |level: Role, ends: Vec<&End>, again: bool| {
        // (its own current one, or the only one it could go on from, stays)
        let mut puts: BTreeSet<SuccessionId> = ends.iter().filter(|e| !e.is_in()).map(|e| e.set).collect();
        if puts.len() == ends.len() && let Some(e) = ends.iter().find(|e| e.own).or(ends.first()) {
            puts.remove(&e.set);
        }
        let by: BTreeSet<ActorKeyId> = ends.iter().map(|e| e.key(level)).collect();
        Succeed { level, names: ends.iter().map(|e| e.set).collect(), puts_out: puts, again: by.first().copied().filter(|_| again), by }
    };
    let held = |l: Role| ends.iter().filter(|e| holds(&e.key(l))).collect::<Vec<_>>();
    let wholes: BTreeSet<SuccessionId> = ends.iter().map(|e| e.whole).collect();
    let all = held(Role::Admin);
    if role == Role::Admin && !all.is_empty() {
        let several = all.iter().any(|e| Some(e.whole) != all.first().map(|e| e.whole));
        let any = all.iter().any(|e| e.keys.iter().any(&due));
        // Invariant: beside a lower set the write keys of which a revoked writer had, that one's own rival of it would stay an end for whoever
        // comes new, so where more is due it is a whole one
        if let [e] = all.as_slice() && any && !due(&e.key(Role::Admin)) && !due(&e.key(Role::Write)) && holds(&e.key(Role::Write)) {
            return vec![of(Role::Write, all, true)];
        }
        return if any || made_last(&all, several) { vec![of(Role::Admin, all, false)] } else { vec![] };
    }
    if role < Role::Write {
        return vec![];
    }
    let mut out = vec![];
    for w in wholes {
        let of_it: Vec<&End> = held(Role::Write).into_iter().filter(|e| e.whole == w && matches!(e.whole_author, SetAuthor::First | SetAuthor::In { .. })).collect();
        let is = |l: Role| of_it.iter().any(|e| due(&e.key(l)));
        let last = made_last(&of_it, false);
        if last || is(Role::Write) || is(Role::Read) {
            let again = !last && !is(Role::Write) && of_it.len() == 1;
            out.push(of(Role::Write, of_it, again));
        }
    }
    out
}

/// Whether this node made the latest of several sets by people who are in: of the whole ones that `ends` are of, or of these.
fn made_last(ends: &[&End], whole: bool) -> bool {
    let made: BTreeMap<SuccessionId, (Ts, bool)> = ends.iter().filter(|e| if whole { matches!(e.whole_author, SetAuthor::In { .. }) } else { e.is_in() }).filter_map(|e| {
        let (m, set, ts) = if whole { (e.whole_author, e.whole, e.whole_made) } else { (e.author, e.set, e.made) };
        if let SetAuthor::In { mine } = m { Some((set, (ts, mine))) } else { None }
    }).collect();
    made.len() > 1 && made.iter().max_by_key(|(s, m)| (m.0, **s)).is_some_and(|m| m.1.1)
}

/// The set this node made and is to hand over, being out, with its admin key, and to which: the one end of those still in, of another
/// whole set, as within one that would replace both (spec/actors.md §8).
pub fn hands_over(ends: &[End], holds: impl Fn(&ActorKeyId) -> bool) -> Option<(SuccessionId, ActorKeyId, SuccessionId)> {
    let mut rest = ends.iter().filter(|e| e.is_in() && e.author != SetAuthor::First);
    let to = rest.next().filter(|_| rest.next().is_none())?;
    let from = ends.iter().find(|e| e.author == SetAuthor::Out { mine: true, may: false } && e.whole != to.whole && holds(&e.key(Role::Admin)))?;
    Some((from.set, from.key(Role::Admin), to.set))
}

/// New keys of an actor.
#[derive(Clone, Debug)]
pub struct Replacing {
    pub gives: Gives,
    pub by: ActingKeys,
    pub seeds: Seeds,
    pub secrets: Vec<ActorSecret>,
}

impl Behind<'_> {
    /// The keys of the ends of F's with the greatest level each is of now.
    fn keys(&self) -> BTreeMap<ActorKeyId, Role> {
        let view = self.actors.get(self.actor);
        LEVELS.into_iter().rev().flat_map(|l| view.into_iter().flat_map(move |v| v.current(l).iter().chain(v.astray(l))).map(move |k| (*k, l))).collect()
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

    /// Each key of an end of F's that is due (spec/actors.md §8), with why. `inner_author_out`: whether who made each end that has a key is
    /// out; `opens`: whether the node holds a seed; `mine`: whether it holds these keys of an actor, by which it would open a seal.
    ///
    /// Invariant: that another lacks a seal is no reason, as one let in without history does not see those from before.
    /// Invariant: a seal to a rival's keys that the node does not go by makes nothing due, or the two sides of a fork of
    /// one actor's keys would replace the keys of another without end.
    pub fn dues(&self, inner_author_out: impl Fn(&ActorKeyId) -> bool, opens: impl Fn(&ActorKeyId) -> bool, mine: impl Fn(&ActorId, &BTreeSet<ActorKeyId>) -> bool) -> BTreeMap<ActorKeyId, SeedWhy> {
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
        self.keys().iter().filter_map(|(k, l)| Some((*k, why(k, *l)?))).collect()
    }

    /// Whether end `e` is the other side's of a fork behind F (spec/actors.md §8): the node does not come to it, and it is due by what is so here
    /// but not on every side. `may`: whether an actor may have a role on the thing on some side.
    ///
    /// Invariant: so the two sides of a fork each keep their own keys, and none replaces what the other made, in turn without end.
    pub fn elsewhere(&self, e: &End, may: impl Fn(&ActorId, Role) -> bool) -> bool {
        let out = |m| matches!(m, SetAuthor::Out { may: true, .. });
        let lacks = |l: Role| self.seals(&e.key(l)).any(|(a, _)| self.roles.get(a).is_none_or(|r| *r < l) && may(a, l));
        // (one key of several levels is of the highest)
        let mut levels = LEVELS.into_iter().filter(|l| LEVELS.into_iter().find(|m| e.key(*m) == e.key(*l)) == Some(*l));
        !e.own && (out(e.author) || out(e.whole_author) || levels.any(lacks))
    }

    /// The seals that the grants ask for and that are absent, of each seed `opens` says the node holds, but for
    /// those `due`.
    pub fn missing(&self, due: &BTreeMap<ActorKeyId, SeedWhy>, opens: impl Fn(&ActorKeyId) -> bool) -> Vec<SeedTo> {
        let mut out = Vec::new();
        for (k, level) in self.keys().iter().filter(|(k, _)| !due.contains_key(*k) && opens(k)) {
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

    /// Whom new keys of F are sealed to at `level`: every key held of F is old, but the one given `again`.
    pub fn planned(&self, level: Role, again: Option<&ActorKeyId>) -> Vec<SealedTo> {
        self.asked(level).filter_map(|a| Some((*a, self.sealing(level, a, |k| Some(k) != again)?))).collect()
    }

    /// The new keys of succession `s`, each of a fresh seed, sealed to those who have the role. They are in the ring after.
    pub fn replace(&self, s: &Succeed, ring: &mut Ring, rng: &mut dyn CryptoRng) -> Result<Replacing, Error> {
        let not_held = Error::Unable("a key of the actor not held");
        let by = s.by.iter().map(|k| ring.secret(self.actor, k).cloned()).collect::<Option<Vec<_>>>().and_then(|k| ActingKeys::new(*self.actor, k)).ok_or(not_held)?;
        let mut fresh = || ActorSecret::from_seed(&Secret32::random(rng));
        let again = s.again.map(|k| self.actors.get(self.actor).and_then(|v| v.key(&k)).cloned().ok_or(Error::Unable("an actor's key not known"))).transpose()?;
        let admin = (s.level == Role::Admin).then(&mut fresh);
        let write = again.is_none().then(&mut fresh);
        let read = fresh();
        let w = again.or(write.as_ref().map(|w| w.key().clone())).ok_or(Error::Unable("no key for write"))?;
        let r = read.key().clone();
        let gives = match &admin {
            Some(a) => Gives::Whole(LevelKeys { admin: a.key().clone(), write: Some(w), read: Some(r) }),
            None => Gives::Lower { write: w, read: Some(r) },
        };
        let level = |l: Role, k: Option<ActorSecret>| k.map(|k| (l, k));
        let secrets: Vec<(Role, ActorSecret)> = [level(Role::Admin, admin), level(Role::Write, write), level(Role::Read, Some(read))].into_iter().flatten().collect();
        let mut seeds = Seeds::default();
        for (l, k) in &secrets {
            ring.act_as(self.actor, k.clone());
            for (actor, to) in self.planned(*l, s.again.as_ref()) {
                self.seal(&mut seeds, ring, SeedTo { key: k.id(), actor, to }, rng)?;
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

    /// The seeds `ring` holds of F's replaced keys for read alone, of those `on` the lines of its current ones, but for those `kept` on the
    /// thing already (spec/actors.md §7): what whoever joins the thing reads the past of F by.
    ///
    /// Invariant: the key of a set put out was made by who is out, or for the other side of a fork: whom that one shut out gets none of it.
    pub fn earlier(&self, ring: &Ring, on: &BTreeSet<ActorKeyId>, kept: &BTreeSet<ActorKeyId>) -> BTreeMap<SeedName, [u8; 32]> {
        let Some(view) = self.actors.get(self.actor) else { return BTreeMap::new() };
        let old = ring.secrets(self.actor).filter(|s| on.contains(&s.id()) && !kept.contains(&s.id()) && view.old(&s.id()) && view.for_read(&s.id()));
        old.map(|s| (SeedName { of: *self.actor, key: s.id() }, *s.seed().expose())).collect()
    }
}

/// The sealing keys of `actor` that `to` names.
pub(crate) fn kems(actors: &Actors, actor: &ActorId, to: &[ActorKeyId]) -> Result<Vec<KemPublicKey>, Error> {
    let of = |k| actors.get(actor).and_then(|a| a.key(k)).map(ActorKey::kem).ok_or(Error::Unable("an actor's key not known"));
    to.iter().map(|k| Ok(KemPublicKey::from_slice(of(k)?)?)).collect()
}
