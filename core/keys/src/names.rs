//! Whom a box is for (spec/keys.md §3 Box names). Its name, and the keys it is sealed to, are hashes that the secret
//! of its actor's grant gives: who holds a thing reads all of its boxes, and who follows it those of the actors whose
//! grant it is shown.

use osis_base::{Actor, KeyId, Tid, Value, encode};
use osis_crypto::Secret32;
use osis_crypto::kdf::{BOX_KEY, BOX_NAME, BOX_SECRET, RECORD_GRANT, kdf};
use osis_schema::codec::Codec;
use osis_schema::core_types::{BoxKey, Keys};
use std::collections::{BTreeMap, BTreeSet};

/// The secret of a mint admin's record grant, from the creation nonce: every follower holds it, as it does the record.
pub fn record_secret(nonce: &[u8]) -> [u8; 32] {
    *kdf(RECORD_GRANT, nonce, &[]).expose()
}

/// What the boxes of an actor are named by, of one secret of its grant.
pub struct BoxSecret(Secret32);

impl BoxSecret {
    pub fn of(secret: &[u8; 32]) -> BoxSecret {
        BoxSecret(kdf(BOX_SECRET, secret, &[]))
    }
    /// The box at key `k` to `actor`. Invariant: it binds the key, so the names of one actor at two keys do not link;
    /// and the actor, as each reader of the thing knows every secret on it.
    pub fn name(&self, k: &KeyId, actor: &Actor) -> BoxKey {
        let input = encode(&Value::List(vec![Value::bytes(&k.0), actor.to_value()]));
        BoxKey { key: *k, actor: *kdf(BOX_NAME, self.0.expose(), &input).expose() }
    }
    /// Key `to` of the actor as its box at `k` gives it.
    pub fn key(&self, k: &KeyId, to: &KeyId) -> KeyId {
        let input = encode(&Value::List(vec![Value::bytes(&k.0), Value::bytes(&to.0)]));
        KeyId(*kdf(BOX_KEY, self.0.expose(), &input).expose())
    }
}

/// The boxes and closed marks of one part that the secrets held name: the actor of each and, for a thing actor, the
/// keys of it that it is sealed to, none for a mark.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Names(BTreeMap<BoxKey, (Actor, BTreeSet<KeyId>)>);

impl Names {
    /// Those of `keys` and of the boxes `boxes` of the `secrets.0` beside it. `secrets`: those held of grants on the
    /// thing, each with its actor; `keys_of`: the keys known of an actor.
    ///
    /// Invariant: a key not known stays under its hash, which is no key's ID, so it reads as a key nothing is heard of.
    pub fn read(keys: &Keys, boxes: &BTreeSet<BoxKey>, secrets: impl IntoIterator<Item = (Actor, [u8; 32])>, keys_of: impl Fn(&Tid) -> std::sync::Arc<BTreeSet<KeyId>>) -> Names {
        let all: BTreeSet<&BoxKey> = keys.sealed_to.keys().chain(boxes).collect();
        let at: BTreeSet<KeyId> = all.iter().map(|b| b.key).collect();
        let mut out = BTreeMap::new();
        if all.is_empty() {
            return Names::default();
        }
        for (actor, s) in secrets {
            let s = BoxSecret::of(&s);
            for k in &at {
                let name = s.name(k, &actor);
                if !all.contains(&name) {
                    continue;
                }
                let mut left = keys.sealed_to.get(&name).cloned().unwrap_or_default();
                let mut to = BTreeSet::new();
                if let Some(m) = actor.thing().filter(|_| !left.is_empty()) {
                    for j in keys_of(&m).iter() {
                        if left.is_empty() {
                            break;
                        }
                        if left.remove(&s.key(k, j)) {
                            to.insert(*j);
                        }
                    }
                }
                to.extend(left);
                out.insert(name, (actor, to));
            }
        }
        Names(out)
    }

    /// Whom box `b` is for and what it is sealed to, where a secret names it.
    pub fn get(&self, b: &BoxKey) -> Option<&(Actor, BTreeSet<KeyId>)> {
        self.0.get(b)
    }
    pub fn iter(&self) -> impl Iterator<Item = (&BoxKey, &Actor, &BTreeSet<KeyId>)> {
        self.0.iter().map(|(b, (a, to))| (b, a, to))
    }
    /// The actors the part's new key leaves out as closed (spec/keys.md §6), as far as it is read whom it marks: it
    /// counts only where each is.
    pub fn closed<'a>(&'a self, keys: &'a Keys) -> impl Iterator<Item = Tid> + 'a {
        self.iter().filter(|(b, ..)| keys.sealed_to.get(b).is_some_and(BTreeSet::is_empty)).filter_map(|x| x.1.thing())
    }
}
