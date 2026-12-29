//! The keys a node opens, and opening more with them (spec/keys.md §3, §7, §12). A ring holds only
//! secrets that match their ID, so nothing anyone wrote in a seal or a history entry puts a false one in.

use crate::parts::{derived_rest, id_of};
use osis_base::{ActorId, ActorKeyId, KeyId, Limits, Tid, decode};
use osis_crypto::{ActorSecret, KemSecret, ReadKey, SealSlot, Secret32, open_hidden, open_history, open_public_seal, open_seal, roles_check};
use osis_schema::Codec;
use osis_schema::core_types::{Hidden, Keys, SealId, Secrets, Seeds};
use std::collections::{BTreeMap, BTreeSet};

/// A held secret with the rest of its ID's hash, by which whoever it is handed on to checks it.
type Held<T> = (T, [u8; 32]);

/// Secrets by thing and key. Invariant: every name in a part is its writer's choice, so a key is asked for
/// as one of the thing the part is on: else a writer naming another thing's key has its readers
/// handed that key by whoever reads both.
#[derive(Clone, Debug, Default)]
pub struct Ring {
    /// Keys of actors, by the seeds held.
    actors: BTreeMap<(ActorId, ActorKeyId), ActorSecret>,
    keys: BTreeMap<(Tid, KeyId), Held<ReadKey>>,
    /// Roles secrets of keys it does not hold.
    roles: BTreeMap<(Tid, KeyId), Held<Secret32>>,
}

impl Ring {
    /// Holds `secret` as a key of `actor`, which the caller knows it to be.
    pub fn act_as(&mut self, actor: &ActorId, secret: ActorSecret) {
        self.actors.insert((*actor, secret.id()), secret);
    }
    pub fn secret(&self, actor: &ActorId, key: &ActorKeyId) -> Option<&ActorSecret> {
        self.actors.get(&(*actor, *key))
    }
    /// Every key of `actor` held.
    pub fn secrets(&self, actor: &ActorId) -> impl Iterator<Item = &ActorSecret> {
        self.actors.range((*actor, ActorKeyId([0; 32]))..=(*actor, ActorKeyId([0xff; 32]))).map(|x| x.1)
    }
    pub fn key(&self, thing: &Tid, id: &KeyId) -> Option<&ReadKey> {
        self.keys.get(&(*thing, *id)).map(|x| &x.0)
    }
    /// Every key of `thing` held, with the rest of its ID's hash.
    pub fn keys(&self, thing: &Tid) -> impl Iterator<Item = (&KeyId, &ReadKey, &[u8; 32])> {
        self.keys.range(run(thing)).map(|((_, id), (k, rest))| (id, k, rest))
    }
    /// Every roles secret held of a key of `thing` that is not.
    pub fn roles_alone(&self, thing: &Tid) -> impl Iterator<Item = (&KeyId, &Secret32, &[u8; 32])> {
        self.roles.range(run(thing)).map(|((_, id), (s, rest))| (id, s, rest))
    }
    pub fn holds(&self, thing: &Tid, id: &KeyId) -> bool {
        self.key(thing, id).is_some()
    }
    /// The roles secret of a key, held for itself or by the key.
    pub fn roles(&self, thing: &Tid, id: &KeyId) -> Option<Secret32> {
        self.carried_roles(thing, id).map(|x| x.0)
    }
    pub(crate) fn carried_key(&self, thing: &Tid, id: &KeyId) -> Option<Held<Secret32>> {
        self.keys.get(&(*thing, *id)).map(|(k, rest)| (k.secret().clone(), *rest))
    }
    pub(crate) fn carried_roles(&self, thing: &Tid, id: &KeyId) -> Option<Held<Secret32>> {
        let at = (*thing, *id);
        self.keys.get(&at).map(|(k, rest)| (k.roles_secret(), *rest)).or_else(|| self.roles.get(&at).cloned())
    }

    /// Holds `key` as key `id` of `thing` where it is that key.
    pub fn take(&mut self, thing: &Tid, id: &KeyId, key: ReadKey, rest: [u8; 32]) -> bool {
        let new = !self.holds(thing, id) && id_of(&key.check(thing), &rest) == *id;
        if new {
            self.roles.remove(&(*thing, *id));
            self.keys.insert((*thing, *id), (key, rest));
        }
        new
    }
    /// Holds `roles` as the roles secret of key `id` of `thing`, not held whole, where it is that one.
    pub fn take_roles(&mut self, thing: &Tid, id: &KeyId, roles: Secret32, rest: [u8; 32]) -> bool {
        let at = (*thing, *id);
        let new = !self.keys.contains_key(&at) && !self.roles.contains_key(&at) && id_of(&roles_check(&roles, thing), &rest) == *id;
        if new {
            self.roles.insert(at, (roles, rest));
        }
        new
    }

    /// The key of `thing` derived at held key `base` for read of actor `m`, its mint admin or itself (spec/keys.md §2), now held.
    pub fn derive(&mut self, thing: &Tid, m: &ActorId, base: &ActorKeyId) -> Option<KeyId> {
        let key = self.secret(m, base)?.derive(thing);
        let rest = derived_rest(thing, base);
        let id = id_of(&key.check(thing), &rest);
        self.take(thing, &id, key, rest);
        Some(id)
    }

    /// The values that `hidden`, a part of aspect `ak` of `thing`, holds under keys held (spec/wire.md §7), but for any
    /// that is no value of its type.
    pub fn open_hidden<T: Codec>(&self, thing: &Tid, ak: &str, hidden: &Hidden) -> Vec<T> {
        let open = |(k, sealed): (&KeyId, &Vec<u8>)| {
            let b = open_hidden(thing, ak, k, self.key(thing, k)?.secret(), sealed).ok()?;
            T::from_value(&decode(&b, &Limits::DEFAULT).ok()?).ok()
        };
        hidden.iter().filter_map(open).collect()
    }

    /// Opens what it can of `seeds`, where `known` says the key named is one of its actor; whether it opened any.
    /// Each opens to the seed of the key named or is false, and gives nothing. Asked again until none gives more.
    pub fn open_seeds(&mut self, seeds: &Seeds, known: impl Fn(&ActorId, &ActorKeyId) -> bool) -> bool {
        let mut new = false;
        let mut take = |ring: &mut Ring, of: &ActorId, key: &ActorKeyId, seed: &Secret32| {
            let secret = ActorSecret::from_seed(seed);
            if secret.id() == *key {
                ring.act_as(of, secret);
                new = true;
            }
        };
        for (id, s) in &seeds.seals {
            let (of, to) = (&id.of, &id.to);
            if self.secret(of, &id.key).is_some() || !known(of, &id.key) {
                continue;
            }
            let names: Vec<ActorKeyId> = s.keys.iter().copied().collect();
            let Some(with) = names.iter().map(|k| self.secret(to, k).map(ActorSecret::kem)).collect::<Option<Vec<&KemSecret>>>() else { continue };
            if let Ok(seed) = open_seal(&SealSlot { of: of.as_bytes(), key: &id.key.0, actor: to, to: &names }, &with, &s.sealed) {
                take(self, of, &id.key, &seed);
            }
        }
        for (name, seed) in &seeds.earlier {
            if self.secret(&name.of, &name.key).is_none() && known(&name.of, &name.key) {
                take(self, &name.of, &name.key, &Secret32::from_bytes(*seed));
            }
        }
        new
    }

    /// Opens what it can of a part on `thing`, whose records `rest_of` gives the rest of the ID of, and notes in `found` whether each is what the part says; whether it opened anything not in `found`. What
    /// opens turns on what is held, so a caller opens its parts again until none gives more. Both parts are
    /// its commit's whole: the word of one not held is none.
    pub fn open(&mut self, thing: &Tid, keys: &Keys, secrets: &Secrets, rest_of: impl Fn(&KeyId) -> Option<[u8; 32]>, found: &mut Found) -> bool {
        let mut new = false;
        for (b, sealed) in &secrets.seals {
            let Some(rest) = rest_of(&b.key).filter(|_| !found.seals.contains_key(b)) else { continue };
            let actor = &b.actor;
            let opened = if actor.is_public() {
                Some(open_public_seal(sealed).ok())
            } else {
                let to: Vec<ActorKeyId> = keys.sealed_to.get(b).into_iter().flatten().copied().collect();
                let with: Option<Vec<&KemSecret>> = to.iter().map(|k| self.secret(actor, k).map(ActorSecret::kem)).collect();
                with.map(|with| open_seal(&SealSlot { of: thing.as_bytes(), key: &b.key.0, actor, to: &to }, &with, sealed).ok())
            };
            let Some(opened) = opened else { continue };
            let s = opened.map(ReadKey::new).filter(|s| id_of(&s.check(thing), &rest) == b.key);
            found.seals.insert(*b, s.is_some());
            if let Some(s) = s {
                self.take(thing, &b.key, s, rest);
            }
            new = true;
        }
        for (k, h) in &secrets.history {
            let Some(key) = self.key(thing, k).filter(|_| !found.history.contains_key(k)) else { continue };
            let names: Vec<(KeyId, bool)> = keys.carries.get(k).into_iter().flatten().map(|k| (*k, true)).chain(h.roles.iter().map(|k| (*k, false))).collect();
            let held = open_history(thing, k, key.secret(), &h.nonce, names.len(), &h.sealed).unwrap_or_default();
            for ((id, whole), (rest, s)) in names.iter().zip(held) {
                if *whole { self.take(thing, id, ReadKey::new(s), rest) } else { self.take_roles(thing, id, s, rest) };
            }
            found.history.insert(*k, names.iter().filter(|(id, whole)| *whole && !self.holds(thing, id)).map(|x| x.0).collect());
            new = true;
        }
        new
    }
}

/// What a node found, opening a role commit's seals and history entries, of what its `keys.0` says of them
/// (spec/keys.md §1).
///
/// Invariant: what a seal is to and an entry carries is its writer's word; whoever can tell it false
/// reads it as not there, so the next writer adds it again and nobody stays locked out by it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Each seal opened: whether it gave its key.
    pub seals: BTreeMap<SealId, bool>,
    /// Each entry opened, by its key: the keys it names and does not hold.
    pub history: BTreeMap<KeyId, BTreeSet<KeyId>>,
}

impl Found {
    /// Whether the entry at `k` names `earlier` and does not hold it.
    pub(crate) fn lacks(&self, k: &KeyId, earlier: &KeyId) -> bool {
        self.history.get(k).is_some_and(|l| l.contains(earlier))
    }
}

/// The entries of `thing`.
fn run(thing: &Tid) -> std::ops::RangeInclusive<(Tid, KeyId)> {
    (*thing, KeyId([0; 32]))..=(*thing, KeyId([0xff; 32]))
}
