//! The keys a node opens, and opening more with them (spec/keys.md §3, §7, §12). A ring holds only
//! secrets that match their ID, so nothing anyone wrote in a box or a history entry puts a false one in.

use crate::parts::{derived_rest, id_of};
use osis_base::{Actor, KeyActorId, KeyId, Tid};
use osis_crypto::{BoxSlot, KemSecret, KeyActor, ReadKey, Secret32, open_box, open_history, open_public_box, roles_check};
use osis_schema::core_types::{Keys, Secrets};
use std::collections::BTreeMap;

/// A held secret with the rest of its ID's hash, by which whoever it is handed on to checks it.
type Held<T> = (T, [u8; 32]);

#[derive(Clone, Debug, Default)]
pub struct Ring {
    /// The node's key actors.
    actors: BTreeMap<KeyActorId, KeyActor>,
    keys: BTreeMap<KeyId, Held<ReadKey>>,
    /// Roles secrets of keys it does not hold.
    roles: BTreeMap<KeyId, Held<Secret32>>,
}

impl Ring {
    pub fn act_as(&mut self, actor: KeyActor) {
        self.actors.insert(actor.id(), actor);
    }
    pub fn key(&self, id: &KeyId) -> Option<&ReadKey> {
        self.keys.get(id).map(|x| &x.0)
    }
    /// Every key held, with the rest of its ID's hash.
    pub fn keys(&self) -> impl Iterator<Item = (&KeyId, &ReadKey, &[u8; 32])> {
        self.keys.iter().map(|(id, (k, rest))| (id, k, rest))
    }
    /// Every roles secret held of a key that is not.
    pub fn roles_alone(&self) -> impl Iterator<Item = (&KeyId, &Secret32, &[u8; 32])> {
        self.roles.iter().map(|(id, (s, rest))| (id, s, rest))
    }
    pub fn holds(&self, id: &KeyId) -> bool {
        self.keys.contains_key(id)
    }
    /// The roles secret of a key, held for itself or by the key.
    pub fn roles(&self, id: &KeyId) -> Option<Secret32> {
        self.key(id).map(ReadKey::roles_secret).or_else(|| self.roles.get(id).map(|x| x.0.clone()))
    }
    pub(crate) fn carried_key(&self, id: &KeyId) -> Option<Held<Secret32>> {
        self.keys.get(id).map(|(k, rest)| (k.secret().clone(), *rest))
    }
    pub(crate) fn carried_roles(&self, id: &KeyId) -> Option<Held<Secret32>> {
        let rest = self.keys.get(id).map(|x| x.1).or_else(|| self.roles.get(id).map(|x| x.1))?;
        Some((self.roles(id)?, rest))
    }

    /// Holds `key` as key `id` of `thing` where it is that key.
    pub fn take(&mut self, thing: &Tid, id: &KeyId, key: ReadKey, rest: [u8; 32]) -> bool {
        let new = !self.holds(id) && id_of(&key.check(thing), &rest) == *id;
        if new {
            self.roles.remove(id);
            self.keys.insert(*id, (key, rest));
        }
        new
    }
    /// Holds `roles` as the roles secret of key `id` of `thing`, not held whole, where it is that one.
    pub fn take_roles(&mut self, thing: &Tid, id: &KeyId, roles: Secret32, rest: [u8; 32]) -> bool {
        let new = !self.holds(id) && !self.roles.contains_key(id) && id_of(&roles_check(&roles, thing), &rest) == *id;
        if new {
            self.roles.insert(*id, (roles, rest));
        }
        new
    }

    /// The key of `thing` derived at held key `base` of its mint admin (spec/keys.md §2), now held.
    pub fn derive(&mut self, thing: &Tid, base: &KeyId) -> Option<KeyId> {
        let key = self.key(base)?.derive(thing);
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
            let Some(rest) = rest_of(&b.key).filter(|_| !self.holds(&b.key)) else { continue };
            let opened = if b.actor == Actor::PUBLIC {
                open_public_box(boxed).ok()
            } else {
                let to: Vec<KeyId> = keys.sealed_to.get(b).into_iter().flatten().copied().collect();
                let with: Option<Vec<&KemSecret>> = match &b.actor {
                    Actor::Key(a) => self.actors.get(a).map(|a| vec![a.kem()]),
                    Actor::Thing(_) => to.iter().map(|k| self.key(k).map(ReadKey::kem)).collect(),
                };
                with.and_then(|with| open_box(&BoxSlot { thing, key: &b.key, actor: &b.actor, to: &to }, &with, boxed).ok())
            };
            new |= opened.is_some_and(|s| self.take(thing, &b.key, ReadKey::new(s), rest));
        }
        for (k, h) in &secrets.history {
            let Some(key) = self.key(k) else { continue };
            let names: Vec<(KeyId, bool)> = keys.carries.get(k).into_iter().flatten().map(|k| (*k, true)).chain(h.roles.iter().map(|k| (*k, false))).collect();
            let Ok(held) = open_history(thing, k, key.secret(), &h.nonce, names.len(), &h.boxed) else { continue };
            for ((id, whole), (rest, s)) in names.into_iter().zip(held) {
                new |= if whole { self.take(thing, &id, ReadKey::new(s), rest) } else { self.take_roles(thing, &id, s, rest) };
            }
        }
        new
    }
}
