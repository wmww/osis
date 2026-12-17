//! What a rotation, a grant, a re-seal and a history add write (spec/keys.md §2, §5-§8): `judge` says
//! whom to box and how, this module draws and seals the secrets.

use crate::held::{ThingKeys, World};
use crate::judge::{Plan, Seal, Sealing, plan, seal_at};
use crate::parts::{Error, key_id, rest};
use crate::{BoxSecret, Readers, Ring};
use osis_base::{Actor, ActorKeys, KeyActorId, KeyId, Tid};
use osis_crypto::{BoxSlot, CryptoRngCore, KemPublicKey, ReadKey, SUITE_1, Secret32, public_box, seal_box, seal_history};
use osis_schema::core_types::{HistoryBox, KemKey, KeyRecord, Keys, Secrets};
use std::collections::{BTreeMap, BTreeSet};

/// What a commit adds to a thing's keys.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// The keys its header says it supersedes.
    pub supersedes: Vec<KeyId>,
    pub keys: Keys,
    pub secrets: Secrets,
}

/// A rotation to write, or the first key of a thing.
#[derive(Clone, Copy)]
pub struct Rotation<'a> {
    /// Every reading actor after the commit, with its floor.
    pub readers: &'a Readers,
    /// The things with a grant of read or above that are closed: the key says so, as it counts only
    /// where they are (spec/keys.md §6).
    pub closed: &'a BTreeSet<Tid>,
    /// For a grant without history (spec/keys.md §8).
    pub anew: bool,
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
    pub world: &'a World,
    pub ring: &'a mut Ring,
    /// Public keys of the key actors on the roster.
    pub key_actors: &'a BTreeMap<KeyActorId, ActorKeys>,
    /// A secret of the grant of each actor on the roster, which names its boxes.
    pub secrets: &'a BTreeMap<Actor, [u8; 32]>,
    pub earlier: Earlier<'a>,
    pub rng: &'a mut dyn CryptoRngCore,
}

impl KeyWriter<'_> {
    fn held(&self) -> ThingKeys {
        self.world.get(&self.thing).map(|k| ThingKeys::clone(k)).unwrap_or_default()
    }

    /// A rotation: the new key's record, its boxes and its history. The key is in the ring after.
    pub fn rotate(&mut self, r: Rotation) -> Result<(KeyId, Made), Error> {
        let Plan { n, floor, supersedes, boxes } = plan(self.world, &self.thing, r.readers, r.anew);
        let key = ReadKey::new(Secret32::random(self.rng));
        let mut out = Made { supersedes: supersedes.into_iter().collect(), ..Made::default() };
        let id = self.record(&mut out, &key, KeyRecord { n, floor, ..blank(&key, &self.thing) });
        for (actor, to) in boxes {
            self.boxed(&mut out, &key, Seal { key: id, actor, to })?;
        }
        for m in r.closed {
            let at = self.names(&Actor::Thing(*m))?.name(&id, &Actor::Thing(*m));
            out.keys.sealed_to.insert(at, BTreeSet::new());
        }
        let earlier: BTreeSet<KeyId> = self.held().known().union(self.earlier.written).copied().collect();
        self.history(&mut out, &id, floor, &earlier)?;
        Ok((id, out))
    }

    /// Boxes at keys the node holds: a grant's to its grantee, or a re-seal's (spec/keys.md §6).
    pub fn boxes(&mut self, out: &mut Made, seals: impl IntoIterator<Item = Seal>) -> Result<(), Error> {
        for s in seals {
            let key = self.ring.key(&self.thing, &s.key).cloned().ok_or(Error::Unable("a box of a key not held"))?;
            self.boxed(out, &key, s)?;
        }
        Ok(())
    }

    /// Records the key of a derived thing at held key `base` of its mint admin `m`, boxed to `m` there,
    /// with the earlier derived keys in its history (spec/keys.md §2 Freezing): the thing is boxed from
    /// then. The grantee's box is `boxes`'.
    pub fn freeze(&mut self, out: &mut Made, m: &Tid, base: &KeyId) -> Result<KeyId, Error> {
        let id = self.ring.derive(&self.thing, m, base).ok_or(Error::Unable("a base not held"))?;
        let key = self.ring.key(&self.thing, &id).cloned().ok_or(Error::Unable("a base not held"))?;
        self.record(out, &key, KeyRecord { base: Some(*base), ..blank(&key, &self.thing) });
        self.boxed(out, &key, Seal { key: id, actor: Actor::Thing(*m), to: BTreeSet::from([*base]) })?;
        let bases = self.world.get(m).map(|m| m.known()).unwrap_or_default();
        let earlier: BTreeSet<KeyId> = bases.iter().filter(|b| *b != base).filter_map(|b| self.ring.derive(&self.thing, m, b)).collect();
        self.history(out, &id, 0, &earlier)?;
        Ok(id)
    }

    /// The history entry owed, if any: the keys held that are no tip and no tip carries, at the newest
    /// current key held that may carry one (spec/keys.md §7).
    pub fn add_history(&mut self) -> Result<Option<Made>, Error> {
        let keys = self.held();
        let tips = keys.tips();
        let lost: BTreeSet<KeyId> = keys.known().union(self.earlier.written).filter(|k| self.ring.holds(&self.thing, k) && (self.earlier.allowed)(k) && !tips.contains(k) && !tips.iter().any(|t| keys.carries(t, k))).copied().collect();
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

    fn record(&mut self, out: &mut Made, key: &ReadKey, r: KeyRecord) -> KeyId {
        let id = key_id(&self.thing, &r);
        self.ring.take(&self.thing, &id, key.clone(), rest(&self.thing, &r));
        out.keys.records.insert(id, r);
        id
    }

    fn names(&self, actor: &Actor) -> Result<BoxSecret, Error> {
        Ok(BoxSecret::of(self.secrets.get(actor).ok_or(Error::Unable("the secret of an actor's grant not held"))?))
    }

    fn boxed(&mut self, out: &mut Made, key: &ReadKey, s: Seal) -> Result<(), Error> {
        let names = self.names(&s.actor)?;
        let at = names.name(&s.key, &s.actor);
        let to: Vec<KeyId> = s.to.iter().copied().collect();
        let kems: Vec<KemPublicKey> = match &s.actor {
            a if *a == Actor::PUBLIC => {
                out.secrets.boxes.insert(at, public_box(key.secret()));
                return Ok(());
            }
            Actor::Key(k) => vec![KemPublicKey::from_slice(self.key_actors.get(k).ok_or(Error::Unable("a key actor's keys not held"))?.kem())?],
            Actor::Thing(m) => {
                let records = &self.world.get(m).ok_or(Error::Unable("an actor's keys not held"))?.records;
                to.iter().map(|k| kem_of(&records.get(k).ok_or(Error::Unable("an actor's keys not held"))?.kem)).collect::<Result<_, _>>()?
            }
        };
        let slot = BoxSlot { thing: &self.thing, key: &s.key, actor: &s.actor, to: &to };
        let v = seal_box(&slot, &kems.iter().collect::<Vec<_>>(), key.secret(), self.rng)?;
        out.secrets.boxes.insert(at, v);
        if !s.to.is_empty() {
            out.keys.sealed_to.insert(at, to.iter().map(|j| names.key(&s.key, j)).collect());
        }
        Ok(())
    }

    /// An entry at key `at`, of floor `floor`: of the keys `earlier`, the secret of each held whose floor
    /// lets it be carried, and the roles secret of each other held.
    ///
    /// Invariant: a key is carried at none of a higher floor, and at none whose reading does not apply
    /// the ends it rests on. Whoever opens the key at which it stands opens the entry, an actor granted
    /// without history and one the other side of a fork removed among them.
    fn history(&mut self, out: &mut Made, at: &KeyId, floor: u64, earlier: &BTreeSet<KeyId>) -> Result<(), Error> {
        let held = self.held();
        let key = self.ring.key(&self.thing, at).cloned().ok_or(Error::Unable("history at a key not held"))?;
        let (mut whole, mut roles) = (BTreeMap::new(), BTreeMap::new());
        for f in earlier.iter().filter(|f| *f != at && (self.earlier.allowed)(f)) {
            let lets = held.floor(f).unwrap_or(0) >= floor;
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
        let (nonce, boxed) = seal_history(&self.thing, at, key.secret(), &carried, self.rng)?;
        out.secrets.history.insert(*at, HistoryBox { nonce, roles: roles.into_keys().collect(), boxed });
        if !whole.is_empty() {
            out.keys.carries.insert(*at, whole.into_keys().collect());
        }
        Ok(())
    }
}

/// The boxes a grant of read or above gives `actor`, of floor `floor`, at each tip of `thing` that
/// `opens` says its author holds (spec/keys.md §6).
pub fn granted(world: &World, thing: &Tid, actor: &Actor, floor: u64, opens: impl Fn(&KeyId) -> bool) -> Vec<Seal> {
    let tips = world.get(thing).map(|k| k.tips()).unwrap_or_default();
    let seal = |k: KeyId| match seal_at(world, thing, &k, actor, floor)? {
        Sealing::To(to) => Some(Seal { key: k, actor: *actor, to }),
        _ => None,
    };
    tips.into_iter().filter(opens).filter_map(seal).collect()
}

fn kem_of(k: &KemKey) -> Result<KemPublicKey, Error> {
    let KemKey::X25519MlKem768(b) = k;
    Ok(KemPublicKey::from_slice(b)?)
}

/// The record of `key` as the first of `thing`.
fn blank(key: &ReadKey, thing: &Tid) -> KeyRecord {
    let kem = KemKey::X25519MlKem768(key.actor_key().as_bytes().to_vec());
    KeyRecord { suite: u64::from(SUITE_1), n: 1, check: key.check(thing), kem, floor: 0, base: None }
}
