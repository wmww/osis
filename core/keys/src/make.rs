//! What a rotation, a grant, a re-seal and a history add write (spec/keys.md §2, §5-§8): `judge` says
//! whom to seal to and how, this module draws and seals the secrets.

use crate::actors::Actors;
use crate::held::ThingKeys;
use crate::judge::{Plan, Seal, plan};
use crate::parts::{Error, key_id, rest};
use crate::seeds::kems;
use crate::{Readers, Ring};
use osis_base::{ActorId, ActingKeyId, KeyId, Tid, encode};
use osis_crypto::{CryptoRng, DataKey, SUITE_1, SealSlot, Secret32, make_seal, seal_hidden, seal_history};
use osis_schema::Codec;
use osis_schema::codec::Uint;
use osis_schema::core_types::{Hidden, HistoryEntry, KeyRecord, Keys, SealId, Secrets};
use std::collections::{BTreeMap, BTreeSet};

/// What a commit adds to a thing's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// The keys its header says it supersedes.
    pub supersedes: Vec<KeyId>,
    pub keys: Keys,
    pub secrets: Secrets,
}

/// What a history entry may hold besides what floors allow (spec/keys.md §7).
#[derive(Clone, Copy)]
pub struct Earlier<'a> {
    /// Keys that do not count here and that a held section is sealed under.
    pub written: &'a BTreeSet<KeyId>,
    /// Whether a key may be carried in this reading (`may_carry`, over what each rests on).
    pub allowed: &'a dyn Fn(&KeyId) -> bool,
}

/// A writer of `thing`'s keys, by what its node holds.
pub struct KeyWriter<'a> {
    pub thing: Tid,
    /// Its keys as held.
    pub keys: &'a ThingKeys,
    /// Of the actors sealed to.
    pub actors: &'a Actors,
    pub ring: &'a mut Ring,
    pub earlier: Earlier<'a>,
    pub rng: &'a mut dyn CryptoRng,
}

impl KeyWriter<'_> {
    /// A rotation, or the first key: the new key's record, its seals to `readers`, every reading actor after the commit
    /// with its floor, and its history; `anew` for a grant without history (spec/keys.md §8). The key is in the ring after.
    pub fn rotate(&mut self, readers: &Readers, anew: bool) -> Result<(KeyId, Made), Error> {
        let Plan { n, floor, supersedes, seals } = plan(self.keys, readers, self.actors, anew);
        let key = DataKey::new(Secret32::random(self.rng));
        let mut out = Made { supersedes: supersedes.into_iter().collect(), ..Made::default() };
        let (Some(n), Some(least)) = (Uint::new(n), Uint::new(floor)) else { return Err(Error::Unable("a key after the last number there is")) };
        let id = self.record(&mut out, &key, KeyRecord { n, floor: least, ..blank(&key, &self.thing) });
        for (actor, to) in seals {
            self.seal(&mut out, &key, Seal { key: id, actor, to })?;
        }
        let earlier: BTreeSet<KeyId> = self.keys.known().union(self.earlier.written).copied().collect();
        self.history(&mut out, &id, floor, &earlier)?;
        Ok((id, out))
    }

    /// Seals of keys the node holds: a grant's to its grantee, or a re-seal's (spec/keys.md §6).
    pub fn seals(&mut self, out: &mut Made, seals: impl IntoIterator<Item = Seal>) -> Result<(), Error> {
        for s in seals {
            let key = self.ring.key(&self.thing, &s.key).cloned().ok_or(Error::Unable("a seal of a key not held"))?;
            self.seal(out, &key, s)?;
        }
        Ok(())
    }

    /// Records the key of a derived thing at held key `base` for read of its mint admin `m`, sealed to `m` there,
    /// with the earlier derived keys in its history (spec/keys.md §2 Freezing): the thing has a sealed key from
    /// then. The grantee's seal is `seals`'.
    pub fn freeze(&mut self, out: &mut Made, m: &ActorId, base: &ActingKeyId) -> Result<KeyId, Error> {
        let id = self.ring.derive(&self.thing, m, base).ok_or(Error::Unable("a base not held"))?;
        let key = self.ring.key(&self.thing, &id).cloned().ok_or(Error::Unable("a base not held"))?;
        self.record(out, &key, KeyRecord { base: Some(*base), ..blank(&key, &self.thing) });
        self.seal(out, &key, Seal { key: id, actor: *m, to: BTreeSet::from([*base]) })?;
        // of a rival's keys that the node does not go by none, as of a thing's own keys (`ThingKeys::astray`)
        let old = |k: &ActingKeyId| self.actors.get(m).is_some_and(|a| a.old(k) || a.current(osis_base::Role::Read).contains(k));
        let bases: Vec<ActingKeyId> = self.ring.secrets(m).map(|s| s.id()).filter(|b| b != base && old(b)).collect();
        let earlier: BTreeSet<KeyId> = bases.iter().filter_map(|b| self.ring.derive(&self.thing, m, b)).collect();
        self.history(out, &id, 0, &earlier)?;
        Ok(id)
    }

    /// The history entry owed, if any: the keys held that are no tip and no tip carries, at the newest
    /// current key held that may carry one (spec/keys.md §7).
    pub fn add_history(&mut self) -> Result<Option<Made>, Error> {
        let keys = self.keys;
        let tips = keys.tips();
        let lost: BTreeSet<KeyId> = keys.known().union(self.earlier.written).filter(|k| self.ring.holds(&self.thing, k) && self.carried(k) && !tips.contains(k) && !tips.iter().any(|t| keys.carries(t, k))).copied().collect();
        let mut at: Vec<(u64, KeyId)> = keys.current().into_iter().filter(|k| self.ring.holds(&self.thing, k)).filter_map(|k| Some((keys.records.get(&k)?.n, k))).collect();
        at.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, k) in at {
            let floor = keys.floor(&k).unwrap_or(0);
            let may: BTreeSet<KeyId> = lost.iter().filter(|f| keys.floor(f).unwrap_or(0) >= floor).copied().collect();
            if !may.is_empty() {
                let mut out = Made::default();
                self.history(&mut out, &k, floor, &may)?;
                return Ok(Some(out));
            }
        }
        Ok(None)
    }

    fn record(&mut self, out: &mut Made, key: &DataKey, r: KeyRecord) -> KeyId {
        let id = key_id(&self.thing, &r);
        self.ring.take(&self.thing, &id, key.clone(), rest(&self.thing, &r));
        out.keys.records.insert(id, r);
        id
    }

    fn seal(&mut self, out: &mut Made, key: &DataKey, s: Seal) -> Result<(), Error> {
        let at = SealId { key: s.key, actor: s.actor };
        let to: Vec<ActingKeyId> = s.to.iter().copied().collect();
        let kems = kems(self.actors, &s.actor, &to)?;
        let slot = SealSlot { of: self.thing.as_bytes(), key: &s.key.0, actor: &s.actor, to: &to };
        let v = make_seal(&slot, &kems.iter().collect::<Vec<_>>(), key.secret(), self.rng)?;
        out.secrets.seals.insert(at, v);
        out.keys.sealed_to.insert(at, s.to);
        Ok(())
    }

    /// Whether a history of this writer may hold key `k`, floors aside.
    fn carried(&self, k: &KeyId) -> bool {
        !self.keys.astray.contains(k) && (self.earlier.allowed)(k)
    }

    /// An entry at key `at`, of floor `floor`: of the keys `earlier`, the secret of each held whose floor
    /// lets it be carried, and the roles secret of each other held.
    ///
    /// Invariant: a key is carried at none of a higher floor, and at none whose reading does not apply
    /// the ends it rests on. Whoever opens the key at which it stands opens the entry, an actor granted
    /// without history and one the other side of a fork revoked among them.
    fn history(&mut self, out: &mut Made, at: &KeyId, floor: u64, earlier: &BTreeSet<KeyId>) -> Result<(), Error> {
        let key = self.ring.key(&self.thing, at).cloned().ok_or(Error::Unable("history at a key not held"))?;
        let (mut whole, mut roles) = (BTreeMap::new(), BTreeMap::new());
        for f in earlier.iter().filter(|f| *f != at && self.carried(f)) {
            let lets = self.keys.floor(f).unwrap_or(0) >= floor;
            if let Some(x) = self.ring.carried_key(&self.thing, f).filter(|_| lets) {
                whole.insert(*f, x);
            } else if let Some(x) = self.ring.carried_roles(&self.thing, f) {
                roles.insert(*f, x);
            }
        }
        if whole.is_empty() && roles.is_empty() {
            return Ok(());
        }
        let carried: Vec<([u8; 32], Secret32)> = whole.values().chain(roles.values()).map(|(s, rest)| (*rest, s.clone())).collect();
        let (nonce, sealed) = seal_history(&self.thing, at, key.secret(), &carried, self.rng)?;
        out.secrets.history.insert(*at, HistoryEntry { nonce, roles: roles.into_keys().collect(), sealed });
        if !whole.is_empty() {
            out.keys.carries.insert(*at, whole.into_keys().collect());
        }
        Ok(())
    }
}

/// `value` as aspect `ak` of `thing` holds it, hidden under its key `key` in `ring` (spec/wire.md §7 `actor.0`, `seeds.0`).
pub fn hide(ring: &Ring, thing: &Tid, ak: &str, key: &KeyId, value: &impl Codec, rng: &mut dyn CryptoRng) -> Result<Hidden, Error> {
    let k = ring.key(thing, key).ok_or(Error::Unable("a key not held"))?;
    let plaintext = osis_crypto::Zeroizing::new(encode(&value.to_value()));
    Ok(BTreeMap::from([(*key, seal_hidden(thing, ak, key, k.secret(), &plaintext, rng)?)]))
}

/// The record of `key` as the first of `thing`.
fn blank(key: &DataKey, thing: &Tid) -> KeyRecord {
    KeyRecord { suite: u32::from(SUITE_1).into(), n: 1.into(), check: key.check(thing), floor: 0.into(), base: None }
}
