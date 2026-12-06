//! Box production: rotations, grants and re-seals (spec/crypto.md §4, spec/permissions.md §3).
//! Boxing an epoch's secret is encrypting under it: callers check the covers rule first
//! (`covers`), except for the epochs a rotation creates.

use crate::aspects::{KeysWrite, SecretsWrite, box_key, from_schema, history_key, keyset, keyset_of, to_schema};
use crate::epoch::{ActorEpochs, Provenance, ROLES, SUITE, Salt, is_newer, newest_of};
use crate::names::{Held, Names};
use crate::open::{HistoryAlts, has_box};
use crate::Error;
use osis_base::{Role, Tid};
use osis_crypto::{
    BoxItem, BoxSlot, CryptoRngCore, Epoch, KemPublicKey, RoleSecret, Secret32, open_form_box, open_history, seal_box, seal_history, HistoryEntry, seal_joint_box, wrap_symmetric_box,
};
use osis_schema::core_types::{BoxKey, JointBox, KemKey, Keys, Sealed, SealedBox, SecretBox, Secrets, SymmetricBox};
use std::collections::{BTreeMap, BTreeSet};

/// What the writer knows of a holder's keys: its keysets per role to seal to, each with its KEM
/// key (one; several ascending: a joint box, spec/crypto.md §4 Seal), and role secrets of the
/// holder the writer holds (symmetric boxes, e.g. a thing's mint admin, or the node's own
/// things).
#[derive(Clone, Debug, Default)]
pub struct HolderKeys {
    pub keysets: BTreeMap<Role, Vec<(Epoch, KemPublicKey)>>,
    pub own: BTreeMap<Role, (Epoch, Secret32)>,
}

impl HolderKeys {
    /// From the holder's `keys.0`: its keysets carrying a KEM key.
    pub fn from_keys(k: &Keys) -> Result<HolderKeys, Error> {
        let mut keysets = BTreeMap::new();
        for r in ROLES {
            if let Some(ks) = keyset_of(k, r) {
                if ks.suite != SUITE {
                    return Err(Error::UnknownSuite(ks.suite));
                }
                // a keyset without a KEM key is sealed to nowhere (spec/crypto.md §3)
                let Some(KemKey::X25519MlKem768(b)) = &ks.kem_key else { continue };
                keysets.insert(r, vec![(from_schema(&ks.epoch)?, KemPublicKey::from_slice(b)?)]);
            }
        }
        Ok(HolderKeys { keysets, own: BTreeMap::new() })
    }

    /// Adds the holder's newest held secrets (writer holds the holder's epochs).
    pub fn with_own(mut self, holder: &ActorEpochs) -> HolderKeys {
        for r in ROLES {
            if let Some((e, s)) = holder.role(r).newest_held() {
                self.own.insert(r, (e, s.secret().clone()));
            }
        }
        self
    }
}

/// A holder to box: its tid, its role on the thing, its keys, and its floor on the thing (spec/crypto.md
/// §4, Floors: boxed only at read epochs whose floor is at least it). The public (`Tid::PUBLIC`)
/// has no keys: it is boxed in the open form (`Recipient::public`).
#[derive(Clone, Debug)]
pub struct Recipient {
    pub holder: Tid,
    pub role: Role,
    pub keys: HolderKeys,
    pub floor: u64,
}

impl Recipient {
    /// The public at `role` from `floor`: boxed in clear.
    pub fn public(role: Role, floor: u64) -> Recipient {
        Recipient { holder: Tid::PUBLIC, role, keys: HolderKeys::default(), floor }
    }
}

/// One role secret to box.
struct Item<'a> {
    role: Role,
    epoch: Epoch,
    secret: &'a Secret32,
}

/// Writes `rcpt`'s boxes for `items` into `out`, one per (role, epoch), keyed with it. False
/// when a needed keyset is unknown.
fn box_items(thing: &Tid, rcpt: &Recipient, items: &[Item], rng: &mut dyn CryptoRngCore, out: &mut SecretsWrite) -> Result<bool, Error> {
    let holder = rcpt.holder;
    for i in items {
        let slot = BoxSlot { thing: *thing, holder, role: i.role, epoch: i.epoch };
        let key = box_key(holder, i.role, &i.epoch);
        // the public: the secret in clear, and no record (it holds no keys, spec/crypto.md
        // §4 Boxes). Invariant: the open form is written only to the zero tid, so a secret is
        // in clear only where its thing's grants give the public that role
        if holder.is_public() {
            let item = BoxItem { role: i.role, epoch: i.epoch, secret: i.secret.clone() };
            out.boxes.insert(key, SecretBox::Open(open_form_box(&slot, &item)?));
            continue;
        }
        let HolderKeys { keysets, own } = &rcpt.keys;
        let b = match keysets.get(&i.role).map(Vec::as_slice) {
            Some(joint @ [_, _, ..]) => self::joint(joint, &slot, i, rng)?,
            ks => match own.get(&i.role) {
                Some((es, s)) if symmetric_box(es, ks.and_then(|k| k.first()).map(|(ek, _)| ek)) => symmetric(&slot, i, s, *es)?,
                _ => {
                    let Some([(ek, pk)]) = ks else { return Ok(false) };
                    sealed(pk, &slot, Some(*ek), i, rng)?
                }
            },
        };
        out.boxes.insert(key, b);
    }
    Ok(true)
}

/// Whether a box to a holder is symmetric under its secret at `own` (the holder's newest
/// the writer holds) rather than sealed to its `keyset` epoch (the newest the writer holds):
/// unless that keyset is newer.
pub fn symmetric_box(own: &Epoch, keyset: Option<&Epoch>) -> bool {
    keyset.is_none_or(|ek| !is_newer(ek, own))
}

fn sealed(pk: &KemPublicKey, slot: &BoxSlot, keyset: Option<Epoch>, i: &Item, rng: &mut dyn CryptoRngCore) -> Result<SecretBox, Error> {
    let item = BoxItem { role: i.role, epoch: i.epoch, secret: i.secret.clone() };
    let sealed = seal_box(pk, slot, keyset, &item, rng)?;
    Ok(SecretBox::Sealed(SealedBox { keyset: keyset.as_ref().map(to_schema), suite: SUITE, sealed: Sealed::X25519MlKem768(sealed) }))
}

/// A joint box to the holder's keysets `ks` (ascending, at least two) (spec/crypto.md §4, Seal).
fn joint(ks: &[(Epoch, KemPublicKey)], slot: &BoxSlot, i: &Item, rng: &mut dyn CryptoRngCore) -> Result<SecretBox, Error> {
    let item = BoxItem { role: i.role, epoch: i.epoch, secret: i.secret.clone() };
    let to: Vec<(Epoch, &KemPublicKey)> = ks.iter().map(|(e, pk)| (*e, pk)).collect();
    let sealed = seal_joint_box(&to, slot, &item, rng)?;
    Ok(SecretBox::Joint(JointBox { keysets: ks.iter().map(|(e, _)| to_schema(e)).collect(), suite: SUITE, sealed: Sealed::X25519MlKem768(sealed) }))
}

/// A symmetric box under the holder's secret `s` of `epoch_s` (spec/crypto.md §4, spec/wire.md
/// §7).
fn symmetric(slot: &BoxSlot, i: &Item, s: &Secret32, epoch_s: Epoch) -> Result<SecretBox, Error> {
    let wrap = wrap_symmetric_box(s, slot, epoch_s, i.secret)?;
    Ok(SecretBox::Symmetric(SymmetricBox { epoch: to_schema(&epoch_s), wrap: wrap.to_vec() }))
}

/// A role's new epoch made by a rotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rotated {
    pub role: Role,
    pub epoch: Epoch,
    pub secret: RoleSecret,
    /// The epochs it supersedes, as a node holding its secret reads them from its commit: those
    /// its keyset lists (`SecretsWrite::rotation_commit`) and those its history box lists.
    pub supersedes: BTreeSet<Epoch>,
    /// The floor its history box writes (spec/crypto.md §4, Floors; 0 but at read).
    pub floor: u64,
}

/// The lowerings every keyset of a rotation carries (spec/crypto.md §4, Carried lowerings): the
/// commits lowering a writer or admin of the thing or of a thing below it that the rotator
/// holds in effect (`lowerings`), and whether the rotation's own commit is one (`lowers`: a
/// keyset cannot name its own commit). A node holds the keyset only once it holds them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Carried {
    pub lowerings: BTreeSet<osis_base::CommitId>,
    pub lowers: bool,
}

/// Per rotated role, the holders a rotation leaves out of it, each with the keysets of it
/// of that role its keyset records, each with its causes' commit IDs (spec/crypto.md §4, Left
/// out): every node holding a cause that stands leaves that holder out at that keyset.
pub type LeftOut = BTreeMap<Role, BTreeMap<Tid, BTreeMap<Epoch, BTreeSet<osis_base::CommitId>>>>;

/// The roles a rotation makes derived (`rotate_leaving_out`), each with the mint admin's epoch and
/// secret it derives from; boxed to nobody.
#[derive(Clone, Debug, Default)]
pub struct Derive {
    pub roles: BTreeMap<Role, (Epoch, Secret32)>,
}

impl Derive {
    fn get(&self, r: &Role) -> Option<&(Epoch, Secret32)> {
        self.roles.get(r)
    }
    fn is_empty(&self) -> bool {
        self.roles.is_empty()
    }
}

/// A rotation's writes (spec/crypto.md §4): one role commit carries them.
#[derive(Clone, Debug)]
pub struct Rotation {
    pub rotated: Vec<Rotated>,
    pub secrets: SecretsWrite,
    pub keys: KeysWrite,
    /// The names every history box it writes carries (spec/crypto.md §4).
    pub names: Names,
    wrap: Option<Epoch>,
}

impl Rotation {
    /// What it rotated of role `r`.
    pub fn role(&self, r: Role) -> Option<&Rotated> {
        self.rotated.iter().find(|x| x.role == r)
    }

    /// Records the new epochs, secrets and names in the rotator's own view. Their establishment
    /// comes from the rotation commit, applied (spec/crypto.md §4); the names are the rotator's
    /// own, held here.
    pub fn record(&self, epochs: &mut ActorEpochs) {
        for r in &self.rotated {
            let re = epochs.role_mut(r.role);
            re.set_history(r.epoch, [self.names.clone()].into(), r.supersedes.iter().copied(), Some(r.floor));
            re.set_secret(r.epoch, r.secret.clone());
        }
    }

    /// `held` (an established view) as the rotation commit being made sees it, before it has an
    /// ID: the rotation recorded and its epochs established, as that commit, applied, establishes
    /// them (its rotations recorded under a placeholder ID; a scratch view, never kept). What the
    /// commit itself writes under them (spec/crypto.md §4: the rotation commit's own writes).
    pub fn preview(&self, held: &ActorEpochs) -> Result<ActorEpochs, Error> {
        let mut a = held.clone();
        self.record(&mut a);
        for (r, e, sup) in self.secrets.rotation_commit(&self.keys)? {
            let re = a.role_mut(r);
            re.set_rotation(e, osis_base::CommitId([0; 32]), sup);
            re.set_established(e, Provenance::Rotated);
        }
        Ok(a)
    }

    /// The read epoch it supersedes whose secret the rotator holds with the greatest n: what the
    /// rotation commit is wrapped under (spec/crypto.md §5). None when read is not rotated.
    pub fn wrap_epoch(&self) -> Option<Epoch> {
        self.wrap
    }
}

/// The boxes a rotation removes (spec/crypto.md §4): those keyed with a rotated role at an epoch
/// whose secret its history box carries (`carried`). A box at an epoch it cannot open, does not
/// hold established or may not carry (below a cut, spec/crypto.md §4 Floors) stands: it still
/// opens for its holder (which then adds that secret to the history where the carry rule lets
/// it, `history_adds`), and anchors and staleness read current epochs only.
fn removals(carried: &BTreeMap<Role, BTreeSet<Epoch>>, held_secrets: &Secrets) -> BTreeSet<BoxKey> {
    held_secrets.boxes.keys().filter(|k| carried.get(&k.role).is_some_and(|c| from_schema(&k.epoch).is_ok_and(|e| c.contains(&e)))).cloned().collect()
}

/// Rotates `roles` of `thing` (spec/crypto.md §4, spec/permissions.md §3): per role a fresh
/// secret at n+1 (n = greatest n of its current and unsuperseded epochs, held or not; epochs merely
/// seen, with no valid rotation commit or snapshot, never count), boxes for every holder holding
/// the role (mint admin included while its record grant stands), the history box of every
/// distinct earlier established secret held with `names` (spec/crypto.md §4: the departures from
/// `thing` the rotator holds), the keyset listing every current and unsuperseded epoch but foreign ones, and the removal of the role's boxes at the epochs whose
/// secret is held. No current secret is needed: an epoch the rotator cannot open is superseded
/// unread, and a holder of its secret adds it to the new epoch's history (`history_adds`).
/// `held` is the rotator's established view of the thing (derived epochs included);
/// `held_secrets` the thing's `secrets.0`. Records no holder
/// left out (`rotate_leaving_out`).
pub fn rotate(thing: &Tid, roles: &BTreeSet<Role>, held: &ActorEpochs, held_secrets: &Secrets, holders: &[Recipient], names: &Names, rng: &mut dyn CryptoRngCore) -> Result<Rotation, Error> {
    rotate_leaving_out(thing, roles, held, held_secrets, holders, &LeftOut::new(), &Carried::default(), &BTreeSet::new(), &Derive::default(), names, false, None, rng)
}

/// `rotate`, each rotated role's keyset recording `left_out` (the holders the rotation
/// leaves out of it, with the keysets of each it was left out at and their causes: `LeftOut`; a
/// keyset with no cause left unrecorded) and carrying
/// `carried` (`Carried`). `cut`: a grant without history (spec/crypto.md §4, Floors): the read
/// floor is its own n and its history box carries no earlier secret, so it removes no box.
/// `seed`: a link key's minting, a rotation from none whose secrets are the seed's
/// `kdf("role <role>", seed)`, not random (spec/crypto.md §3); refused for any other rotation.
/// `bare`: the rotated roles whose keysets carry no KEM key (spec/crypto.md §3, Published KEM
/// keys: the rotator decides). `derive`: the rotated roles made derived (spec/crypto.md §4
/// Derived epochs), each from the mint admin's epoch and secret given, under a fresh salt; the
/// caller decides by May derive and boxes no derived epoch to the mint admin (`holders`).
#[allow(clippy::too_many_arguments)]
pub fn rotate_leaving_out(thing: &Tid, roles: &BTreeSet<Role>, held: &ActorEpochs, held_secrets: &Secrets, holders: &[Recipient], left_out: &LeftOut, carried: &Carried, bare: &BTreeSet<Role>, derive: &Derive, names: &Names, cut: bool, seed: Option<&Secret32>, rng: &mut dyn CryptoRngCore) -> Result<Rotation, Error> {
    if seed.is_some() && (ROLES.iter().any(|q| held.role(*q).epochs().next().is_some()) || !derive.is_empty()) {
        return Err(Error::Mismatch("only a random rotation from none takes a link key's seed"));
    }
    let mut rotated = Vec::new();
    let mut secrets = SecretsWrite::default();
    let mut keys = KeysWrite::default();
    let mut wrap = None;
    let mut in_history: BTreeMap<Role, BTreeSet<Epoch>> = BTreeMap::new();
    let mut floors: BTreeMap<Role, u64> = BTreeMap::new();
    for &r in roles {
        let re = held.role(r);
        // current and unsuperseded: an epoch whose names this node does not meet is current
        // wherever its secret is not held, so it counts for n and is listed
        let current: BTreeSet<Epoch> = re.current().into_iter().chain(re.unsuperseded()).chain(re.lapsed()).collect();
        // no epoch of any role at all (none derived either: minted with a key), n counted
        // as 0; a thing with epochs of other roles but none current of this one cannot rotate it
        let n = match current.iter().map(Epoch::n).max() {
            Some(n) => n,
            None if ROLES.iter().all(|q| held.role(*q).epochs().next().is_none()) => 0,
            None => return Err(Error::NoEpoch(r)),
        };
        // derived: the epoch at the rotator's epoch of M one above n (at least: an offset is
        // never negative), under a fresh salt (spec/crypto.md §4 Derived epochs)
        let salt = derive.get(&r).map(|(me, _)| {
            let mut b = [0u8; 16];
            rng.fill_bytes(&mut b);
            Salt { salt: b, offset: (n + 1).saturating_sub(me.n()) }
        });
        let (epoch, secret) = match (derive.get(&r), &salt) {
            (Some((me, ms)), Some(salt)) => {
                let (e, s) = ActorEpochs::derived_epoch(thing, r, me, ms, salt);
                (e, RoleSecret::new(s))
            }
            _ => {
                let secret = RoleSecret::new(match seed {
                    Some(s) => osis_crypto::link_key_role_secret(s, r),
                    None => Secret32::random(rng),
                });
                (Epoch::derive(thing, r, n + 1, &secret)?, secret)
            }
        };
        // the floor (spec/crypto.md §4, Floors): a cut's own n; else the greatest floor among
        // its rotator and the holders it boxes (each boxed, none handed what lies below its own)
        let cut = cut && r == Role::Read;
        let floor = match (cut, re.has_floors()) {
            (true, _) => n + 1,
            (false, true) => holders.iter().filter(|m| m.role >= r).map(|m| m.floor).max().unwrap_or(0).max(re.own_floor()).min(n + 1),
            (false, false) => 0,
        };
        let established: Vec<(Epoch, Secret32)> = re.held_established().filter(|(e, _)| e.n() <= n).map(|(e, s)| (e, s.secret().clone())).collect();
        if r == Role::Read {
            // the greatest n it supersedes whose secret is held: one exists whenever any read
            // secret is held (the rotator may hold no current one). By n, not order n
            // (spec/crypto.md §5): encrypting nodes judge from the thing's own epochs, where derived
            // ones keep no order n
            wrap = newest_of(established.iter().map(|(e, _)| e));
        }
        // the carry rule (spec/crypto.md §4): what its floor lets in (its rotator's is at most it);
        // a cut's floor, its own n, none
        let earlier: Vec<(Epoch, Secret32)> = established.into_iter().filter(|(e, _)| !cut && re.carries_into(floor, e)).collect();
        in_history.insert(r, earlier.iter().map(|(e, _)| *e).collect());
        floors.insert(r, floor);
        // every earlier roles secret held, the carry rule aside (spec/crypto.md §4, Roles secrets)
        let roles = re.held_roles().into_iter().filter(|(e, _)| e.n() <= n).collect();
        let entry = HistoryEntry { earlier: earlier.clone(), names: names.to_value(), floor, roles };
        secrets.history.insert(history_key(r, &epoch), seal_history(&secret, thing, r, &epoch, &entry)?);
        // the keyset lists its current epochs but derived ones (listed by salt) and foreign ones
        // (spec/crypto.md §4 Holders, Foreign: its history box carries them; listed, the other
        // side of a fork below would find its own keysets stale, ForkDepth `FD_fork_list`)
        let listed: BTreeSet<Epoch> = current.iter().filter(|e| re.provenance(e) != Some(Provenance::Derived) && !re.is_foreign(e)).copied().collect();
        let salts = re.live_salts();
        let mut ks = keyset(r, &epoch, &secret, &listed, names, salt.is_none() && !bare.contains(&r));
        ks.salts = salts;
        // a derived rotation's keyset carries its salt and offset and no public key (spec/wire.md §7)
        if let Some(salt) = salt {
            ks.key = None;
            ks.salt = Some(salt.salt);
            ks.offset = Some(salt.offset);
        }
        // a keyset with no cause is never recorded (spec/wire.md §7 Left out: nonempty, a reader
        // takes such a body as bad input); it would count for nothing (spec/crypto.md §4 Left
        // out: every block has a cause), and M stays unboxed all the same
        for (m, out) in left_out.get(&r).into_iter().flatten() {
            let out: BTreeMap<_, _> = out.iter().filter(|(_, causes)| !causes.is_empty()).map(|(x, causes)| (to_schema(x), causes.clone())).collect();
            if !out.is_empty() {
                ks.left_out.insert((*m).into(), out);
            }
        }
        ks.lowerings = carried.lowerings.clone();
        ks.lowers = carried.lowers;
        keys.keysets.insert(r, ks);
        let supersedes = listed.iter().copied().chain(earlier.iter().map(|(e, _)| *e)).collect();
        rotated.push(Rotated { role: r, epoch, secret, supersedes, floor });
    }
    // a random sync keyset's claim epoch (spec/crypto.md §3): the newest current read epoch the
    // rotator holds with the rotation applied, the new read epoch where read rotates with it; and
    // its step key, from the claim epoch's roles secret (spec/sync-store.md §3 Step key)
    if let Some(ks) = keys.keysets.get_mut(&Role::Sync).filter(|ks| ks.salt.is_none()) {
        let read = held.role(Role::Read);
        let claim = match rotated.iter().find(|x| x.role == Role::Read) {
            Some(x) => Some((x.epoch, osis_crypto::roles_secret(x.secret.secret()))),
            None => newest_of(read.current().iter().filter(|e| read.secret(e).is_some())).and_then(|e| Some((e, read.checked_roles(&e)?))),
        };
        let (claim, roles) = claim.ok_or(Error::NoEpoch(Role::Read))?;
        let sync = rotated.iter().find(|x| x.role == Role::Sync).ok_or(Error::NoEpoch(Role::Sync))?;
        ks.claim = Some(to_schema(&claim));
        ks.step_key = Some(osis_crypto::step_secret(sync.secret.secret(), &roles).public());
    }
    secrets.removed = removals(&in_history, held_secrets);
    // a holder with no keyset known for a role it holds is left unboxed (re-sealed later)
    for m in holders {
        // the boxing rule (spec/crypto.md §4): at a read epoch of floor at least the holder's
        let allowed = |x: &&Rotated| !held.role(x.role).has_floors() || floors.get(&x.role).is_some_and(|f| *f >= m.floor);
        // a derived new epoch boxed to nobody (spec/crypto.md §4 Derived epochs, Boxed: May
        // derive leaves no holder outside the mint admin at the role)
        let derived = |x: &&Rotated| derive.roles.contains_key(&x.role);
        let items: Vec<Item> = rotated.iter().filter(|x| x.role <= m.role).filter(allowed).filter(|x| !derived(x)).map(|x| Item { role: x.role, epoch: x.epoch, secret: &x.secret }).collect();
        if !items.is_empty() {
            box_items(thing, m, &items, rng, &mut secrets)?;
        }
    }
    // each box to a holder recorded beside its keyset, naming the keysets the box names
    // (spec/crypto.md §4 Box records): what makes the new epoch foreign where one is held
    // invalid or foreign
    keys.sealed = secrets.boxes.iter().filter(|(k, _)| !k.holder.0.is_public()).map(|(k, b)| (k.clone(), box_keysets(b).into_iter().collect())).collect();
    Ok(Rotation { rotated, secrets, keys, names: names.clone(), wrap })
}

/// What a node writes as the history box of one current epoch (spec/crypto.md §4, History box):
/// the earlier secrets the live entries it opens list and every earlier superseded established
/// secret it holds (a current fork's travels by box and by the rotation listing it, never by history: what an epoch
/// supersedes is read alike by every node, its keyset listing every fork its rotator knew),
/// with the epoch's names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryBox {
    /// Every earlier secret the entry carries, by epoch.
    pub earlier: BTreeMap<Epoch, Secret32>,
    /// The epochs the live entries of the key list (what holders of the epoch read already).
    pub listed: BTreeSet<Epoch>,
    /// The epoch's names, copied from a met entry (a bound one first).
    pub names: Names,
    /// The epoch's floor as this node reads it (spec/crypto.md §4, Floors), written again.
    pub floor: u64,
    /// Every earlier roles secret the entry carries apart from `earlier` (spec/crypto.md §4,
    /// Roles secrets): those the live entries list and every one held.
    pub roles: BTreeMap<Epoch, Secret32>,
    /// The epochs whose roles secret the live entries list.
    pub roles_listed: BTreeSet<Epoch>,
}

impl HistoryBox {
    /// The entry it writes at its epoch.
    fn entry(&self) -> HistoryEntry {
        HistoryEntry {
            earlier: self.earlier.iter().map(|(x, sx)| (*x, sx.clone())).collect(),
            names: self.names.to_value(),
            floor: self.floor,
            roles: self.roles.iter().map(|(x, rx)| (*x, rx.clone())).collect(),
        }
    }

    /// It carries a secret or roles secret no live entry lists (a history add is due).
    pub fn adds(&self) -> bool {
        self.earlier.keys().any(|x| !self.listed.contains(x)) || self.roles.keys().any(|x| !self.roles_listed.contains(x) && !self.listed.contains(x))
    }
}

/// Per (role, current epoch) whose secret is held established: its history box as this node
/// writes it.
pub type HistoryBoxes = BTreeMap<(Role, Epoch), HistoryBox>;

/// The history boxes this node writes for the current established epochs of `thing` whose secret
/// it holds (spec/crypto.md §4): each opened live entry's secrets (`alts`: the live entries of
/// keys holding several), plus every earlier established secret held, and the names of a met
/// entry (`names_held`). An epoch no met entry names is left out: nothing is written under it.
pub fn history_boxes(thing: &Tid, held: &ActorEpochs, secrets: &Secrets, alts: &HistoryAlts, names_held: &dyn Held) -> HistoryBoxes {
    let mut out = HistoryBoxes::new();
    for r in ROLES {
        let re = held.role(r);
        for e in re.current() {
            let Some(s) = re.get(&e).and_then(|i| i.checked()) else { continue };
            let Some(names) = re.history_names(r, &e, names_held) else { continue };
            let k = history_key(r, &e);
            let mut earlier: BTreeMap<Epoch, Secret32> = BTreeMap::new();
            let mut listed = BTreeSet::new();
            let mut roles: BTreeMap<Epoch, Secret32> = BTreeMap::new();
            let mut roles_listed = BTreeSet::new();
            for ct in secrets.history.get(&k).into_iter().chain(alts.get(&k).into_iter().flatten()) {
                let Ok(h) = open_history(s, thing, r, &e, ct) else { continue };
                for (x, sx) in h.earlier {
                    listed.insert(x);
                    earlier.insert(x, sx);
                }
                for (x, rx) in h.roles {
                    roles_listed.insert(x);
                    roles.insert(x, rx);
                }
            }
            // every earlier roles secret held, the carry rule aside (spec/crypto.md §4, Roles
            // secrets)
            for (x, rx) in re.held_roles().into_iter().filter(|(x, _)| x.n() < e.n()) {
                roles.entry(x).or_insert(rx);
            }
            // the carry rule (spec/crypto.md §4): what the live entries list goes again as it is
            // (every holder of e reads it already); what this node adds, only as e's floor and
            // its rotator's let in
            for (x, sx) in re.held_established().filter(|(x, _)| x.n() < e.n() && !re.is_current(x) && re.carries(&e, x)) {
                earlier.entry(x).or_insert_with(|| sx.secret().clone());
            }
            roles.retain(|x, _| !earlier.contains_key(x));
            out.insert((r, e), HistoryBox { earlier, listed, names, floor: re.floor(&e), roles, roles_listed });
        }
    }
    out
}

/// A **history add** (spec/crypto.md §4): the history boxes of `hist` (this node's, for the
/// epochs it may encrypt under) carrying an earlier secret or roles secret no live entry lists,
/// each written whole beside the entries there (a put of a new entry, resetting nothing: any
/// holder of the epoch may add one). Empty when every one held is listed already.
pub fn history_adds(thing: &Tid, held: &ActorEpochs, hist: &HistoryBoxes) -> Result<SecretsWrite, Error> {
    let mut out = SecretsWrite::default();
    for ((r, e), h) in hist {
        if !h.adds() {
            continue;
        }
        let Some(s) = held.role(*r).get(e).and_then(|i| i.checked()) else { continue };
        out.history.insert(history_key(*r, e), seal_history(s, thing, *r, e, &h.entry())?);
    }
    Ok(out)
}

/// A grant or a re-share (spec/crypto.md §4, spec/permissions.md §3): `rcpt`'s boxes for `roles`
/// (those at or below its role) at each of their current (established) epochs whose secret is
/// held, with those epochs' history boxes written again from `hist` (`history_boxes`: what the
/// live entries list and what this node holds). `Ok(None)` when a needed keyset is unknown;
/// `Error::NoSecret` when a role has no such epoch held.
pub fn box_holder(
    thing: &Tid,
    held: &ActorEpochs,
    hist: &HistoryBoxes,
    rcpt: &Recipient,
    roles: &BTreeSet<Role>,
    rng: &mut dyn CryptoRngCore,
) -> Result<Option<SecretsWrite>, Error> {
    let mut out = box_at(thing, held, hist, rcpt, roles, &|_, _| true, rng)?;
    // a grant with history also boxes each dropped epoch held that the holder's floor allows: no
    // history entry carries it on (spec/crypto.md §4, Floors)
    if let Some(w) = &mut out
        && roles.contains(&Role::Read)
        && rcpt.role >= Role::Read
        && !box_items(thing, rcpt, &dropped_items(held, rcpt, held.role(Role::Read).dropped()), rng, w)?
    {
        return Ok(None);
    }
    Ok(out)
}

/// One role a freezing grant freezes (spec/crypto.md §4 Derived epochs, Freezing): its derived
/// epoch, that epoch's epoch of the mint admin, and of sync its step key and claim epoch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Freeze {
    pub role: Role,
    pub epoch: Epoch,
    pub base: Epoch,
    pub step: Option<([u8; 32], Epoch)>,
}

/// The write of a grant freezing `frozen` (spec/crypto.md §4 Derived epochs, Freezing): each of
/// `rcpts` (the grantee and the mint admin) boxed at each frozen epoch at or below its role that
/// its floor allows, each frozen epoch's history box written again from `hist` (what its writer
/// holds) with no names, as its frozen keyset says, and the frozen keysets. `Ok(None)` when a
/// needed keyset is unknown; `Error::NoSecret` when a frozen epoch's secret is not held.
pub fn freeze(thing: &Tid, held: &ActorEpochs, hist: &HistoryBoxes, rcpts: &[Recipient], frozen: &[Freeze], rng: &mut dyn CryptoRngCore) -> Result<Option<(SecretsWrite, KeysWrite)>, Error> {
    let mut out = SecretsWrite::default();
    let mut keys = KeysWrite::default();
    for f in frozen {
        let re = held.role(f.role);
        let s = re.secret(&f.epoch).ok_or(Error::NoSecret(f.role))?;
        let mut h = hist.get(&(f.role, f.epoch)).cloned().unwrap_or_else(|| HistoryBox { earlier: BTreeMap::new(), listed: BTreeSet::new(), names: Names::default(), floor: re.floor(&f.epoch), roles: BTreeMap::new(), roles_listed: BTreeSet::new() });
        h.names = Names::default();
        out.history.insert(history_key(f.role, &f.epoch), seal_history(s, thing, f.role, &f.epoch, &h.entry())?);
        keys.keysets.insert(f.role, crate::aspects::frozen_keyset(&f.epoch, &f.base, f.step));
    }
    for rcpt in rcpts {
        let items: Vec<Item> = frozen
            .iter()
            .filter(|f| f.role <= rcpt.role && held.role(f.role).allows(&f.epoch, rcpt.floor))
            .filter_map(|f| Some(Item { role: f.role, epoch: f.epoch, secret: held.role(f.role).secret(&f.epoch)? }))
            .collect();
        if !box_items(thing, rcpt, &items, rng, &mut out)? {
            return Ok(None);
        }
    }
    Ok(Some((out, keys)))
}

/// The **tip add** (spec/crypto.md §4, Floors): boxes of the dropped epochs `epochs` (secrets
/// held) to `rcpt`, each that its floor allows. `Ok(None)` when a needed keyset is unknown.
pub fn box_dropped(thing: &Tid, held: &ActorEpochs, rcpt: &Recipient, epochs: &BTreeSet<Epoch>, rng: &mut dyn CryptoRngCore) -> Result<Option<SecretsWrite>, Error> {
    let mut out = SecretsWrite::default();
    Ok(box_items(thing, rcpt, &dropped_items(held, rcpt, epochs.iter().copied()), rng, &mut out)?.then_some(out))
}

/// The items of dropped read epochs `epochs` whose secret is held and `rcpt`'s floor allows.
fn dropped_items<'a>(held: &'a ActorEpochs, rcpt: &Recipient, epochs: impl IntoIterator<Item = Epoch>) -> Vec<Item<'a>> {
    let re = held.role(Role::Read);
    epochs.into_iter().filter(|f| re.allows(f, rcpt.floor)).filter_map(|f| re.secret(&f).map(|s| Item { role: Role::Read, epoch: f, secret: s })).collect()
}

/// The re-seal the trigger asks for (`reseal_needed`): `box_holder` at only the current epochs
/// `rcpt` has no box at in `boxed` (`reseal_missing`), so it puts boxes and replaces only ignored ones;
/// `Error::NoSecret` when a role
/// has no such epoch held.
pub fn reseal_holder(
    thing: &Tid,
    held: &ActorEpochs,
    boxed: &Secrets,
    hist: &HistoryBoxes,
    rcpt: &Recipient,
    roles: &BTreeSet<Role>,
    rng: &mut dyn CryptoRngCore,
) -> Result<Option<SecretsWrite>, Error> {
    box_at(thing, held, hist, rcpt, roles, &|r, e| !has_box(thing, boxed, &box_key(rcpt.holder, r, e)), rng)
}

/// `box_holder` at the current epochs `want` names.
fn box_at(
    thing: &Tid,
    held: &ActorEpochs,
    hist: &HistoryBoxes,
    rcpt: &Recipient,
    roles: &BTreeSet<Role>,
    want: &dyn Fn(Role, &Epoch) -> bool,
    rng: &mut dyn CryptoRngCore,
) -> Result<Option<SecretsWrite>, Error> {
    let mut items = Vec::new();
    for &r in roles.iter().filter(|r| **r <= rcpt.role) {
        let re = held.role(r);
        // a role whose current epochs are all derived ones the holder is never boxed boxes nothing
        let current = re.current();
        if !current.is_empty() && current.iter().all(|e| !crate::boxed_to(held, r, e)) {
            continue;
        }
        let mut any = false;
        for e in current.into_iter().filter(|e| crate::boxed_to(held, r, e) && want(r, e) && re.allows(e, rcpt.floor)) {
            if let Some(s) = re.secret(&e) {
                items.push(Item { role: r, epoch: e, secret: s });
                any = true;
            }
        }
        if !any {
            return Err(Error::NoSecret(r));
        }
    }
    let mut out = SecretsWrite::default();
    if !box_items(thing, rcpt, &items, rng, &mut out)? {
        return Ok(None);
    }
    for i in &items {
        if let Some(h) = hist.get(&(i.role, i.epoch)) {
            out.history.insert(history_key(i.role, &i.epoch), seal_history(i.secret, thing, i.role, &i.epoch, &h.entry())?);
        }
    }
    Ok(Some(out))
}

/// The keysets of its holder its box `b` names (a sealed box's recipient keyset epoch, a
/// symmetric one's epoch of s, a joint one's keysets).
pub fn box_keysets(b: &SecretBox) -> Vec<Epoch> {
    match b {
        SecretBox::Sealed(x) => x.keyset.iter().filter_map(|e| from_schema(e).ok()).collect(),
        SecretBox::Symmetric(x) => from_schema(&x.epoch).into_iter().collect(),
        SecretBox::Joint(x) => x.keysets.iter().filter_map(|e| from_schema(e).ok()).collect(),
        SecretBox::Open(_) => Vec::new(),
    }
}

/// The roles a grant of `role` boxes: every role at or below it.
pub fn roles_up_to(role: Role) -> BTreeSet<Role> {
    ROLES.into_iter().filter(|r| *r <= role).collect()
}
