//! The keys a node opens, and opening more with them (spec/keys.md §3, §7, §12). A ring holds only
//! secrets that match their ID, so nothing anyone wrote in a box or a history entry puts a false one in.

use crate::parts::{derived_rest, id_of};
use osis_base::{Actor, KeyActorId, KeyId, Tid};
use osis_crypto::{BoxSlot, KemSecret, KeyActor, ReadKey, Secret32, open_box, open_history, open_public_box, roles_check};
use osis_schema::core_types::{Keys, Secrets};
use std::collections::BTreeMap;

/// A held secret with the rest of its ID's hash, by which whoever it is handed on to checks it.
type Held<T> = (T, [u8; 32]);

/// Secrets by thing and key. Invariant: every name in a part is its writer's choice, so a key is asked for
/// as one of the thing the part is on: else a writer naming another thing's key has its readers
/// handed that key by whoever reads both.
#[derive(Clone, Debug, Default)]
pub struct Ring {
    /// The node's key actors.
    actors: BTreeMap<KeyActorId, KeyActor>,
    keys: BTreeMap<(Tid, KeyId), Held<ReadKey>>,
    /// Roles secrets of keys it does not hold.
    roles: BTreeMap<(Tid, KeyId), Held<Secret32>>,
}

impl Ring {
    pub fn act_as(&mut self, actor: KeyActor) {
        self.actors.insert(actor.id(), actor);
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

    /// The key of `thing` derived at held key `base` of its mint admin `m` (spec/keys.md §2), now held.
    pub fn derive(&mut self, thing: &Tid, m: &Tid, base: &KeyId) -> Option<KeyId> {
        let key = self.key(m, base)?.derive(thing);
        let rest = derived_rest(thing, base);
        let id = id_of(&key.check(thing), &rest);
        self.take(thing, &id, key, rest);
        Some(id)
    }

    /// Opens what it can of a part on `thing`, whose records `rest_of` gives the rest of the ID of;
    /// whether it came to hold anything. What a part gives turns on what is held, so a caller opens its
    /// parts again until none gives more.
    pub fn open(&mut self, thing: &Tid, keys: &Keys, secrets: &Secrets, rest_of: impl Fn(&KeyId) -> Option<[u8; 32]>) -> bool {
        let mut new = false;
        for (b, boxed) in &secrets.boxes {
            let Some(rest) = rest_of(&b.key).filter(|_| !self.holds(thing, &b.key)) else { continue };
            let opened = if b.actor == Actor::PUBLIC {
                open_public_box(boxed).ok()
            } else {
                let to: Vec<KeyId> = keys.sealed_to.get(b).into_iter().flatten().copied().collect();
                let with: Option<Vec<&KemSecret>> = match &b.actor {
                    Actor::Key(a) => self.actors.get(a).map(|a| vec![a.kem()]),
                    Actor::Thing(m) => to.iter().map(|k| self.key(m, k).map(ReadKey::kem)).collect(),
                };
                with.and_then(|with| open_box(&BoxSlot { thing, key: &b.key, actor: &b.actor, to: &to }, &with, boxed).ok())
            };
            new |= opened.is_some_and(|s| self.take(thing, &b.key, ReadKey::new(s), rest));
        }
        for (k, h) in &secrets.history {
            let Some(key) = self.key(thing, k) else { continue };
            let names: Vec<(KeyId, bool)> = keys.carries.get(k).into_iter().flatten().map(|k| (*k, true)).chain(h.roles.iter().map(|k| (*k, false))).collect();
            let Ok(held) = open_history(thing, k, key.secret(), &h.nonce, names.len(), &h.boxed) else { continue };
            for ((id, whole), (rest, s)) in names.into_iter().zip(held) {
                new |= if whole { self.take(thing, &id, ReadKey::new(s), rest) } else { self.take_roles(thing, &id, s, rest) };
            }
        }
        new
    }
}

/// The entries of `thing`.
fn run(thing: &Tid) -> std::ops::RangeInclusive<(Tid, KeyId)> {
    (*thing, KeyId([0; 32]))..=(*thing, KeyId([0xff; 32]))
}
