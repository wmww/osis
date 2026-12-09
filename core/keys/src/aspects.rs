//! `keys.0` and `secrets.0` contents and the writes rotations, grants and re-seals make to them
//! (spec/crypto.md §3, spec/keys.md §1 Epochs and keysets; types: osis-schema `core_types`).

use crate::epoch::{ThingEpochs, Listed, SUITE};
use crate::names::Names;
use crate::Error;
use osis_base::{CommitId, Role};
use osis_crypto::{Epoch, RoleSecret};
use osis_schema::core_types::{self as ct, BoxKey, HistoryKey, KemKey, Keys, Keyset, SecretBox, Secrets};
use std::collections::{BTreeMap, BTreeSet};

pub fn to_schema(e: &Epoch) -> ct::Epoch {
    ct::Epoch { n: e.n(), nonce: *e.nonce() }
}

pub fn from_schema(e: &ct::Epoch) -> Result<Epoch, Error> {
    Ok(Epoch::new(e.n, e.nonce)?)
}

pub fn box_key(holder: osis_base::Tid, role: Role, epoch: &Epoch) -> BoxKey {
    BoxKey { holder: holder.into(), role, epoch: to_schema(epoch) }
}

pub fn history_key(role: Role, epoch: &Epoch) -> HistoryKey {
    HistoryKey { role, epoch: to_schema(epoch) }
}

/// The keyset of an epoch: where `kem`, its KEM public key `kdf("kem", secret)` (spec/crypto.md
/// §3; the rotator decides by Published KEM keys), listing `supersedes` and the digest of the
/// rotation's `names` (spec/keys.md §1 Epochs and keysets), with no left-out keysets or carried lowerings yet (`produce::rotate`
/// adds them). Of role `r`, a write epoch's write key as `key`
/// (spec/crypto.md §3).
pub fn keyset(r: Role, epoch: &Epoch, secret: &RoleSecret, supersedes: &BTreeSet<Epoch>, names: &Names, kem: bool) -> Keyset {
    let key = (r == Role::Write).then(|| ct::SigningKey::Ed25519(osis_crypto::role_key(osis_crypto::RoleKey::Write, secret.secret()).verifying_key().to_bytes().to_vec()));
    Keyset {
        epoch: to_schema(epoch),
        kem_key: kem.then(|| KemKey::X25519MlKem768(secret.kem().public().as_bytes().to_vec())),
        suite: SUITE,
        supersedes: supersedes.iter().map(to_schema).collect(),
        names: names.digest(),
        left_out: BTreeMap::new(),
        lowerings: BTreeSet::new(),
        lowers: false,
        key,
        frozen: None,
    }
}

/// The frozen keyset of derived epoch `epoch` of role `r` (spec/keys.md §3 Derived epochs,
/// Freezing; spec/wire.md §7): `base` its epoch of the mint admin; no KEM key, write key or
/// list, the digest of no names.
pub fn frozen_keyset(epoch: &Epoch, base: &Epoch) -> Keyset {
    Keyset {
        epoch: to_schema(epoch),
        kem_key: None,
        suite: SUITE,
        supersedes: BTreeSet::new(),
        names: Names::default().digest(),
        left_out: BTreeMap::new(),
        lowerings: BTreeSet::new(),
        lowers: false,
        key: None,
        frozen: Some(to_schema(base)),
    }
}

/// What the rotation writing keyset `ks` lists (spec/keys.md §1 Lists), and its epoch of the
/// mint admin where it is frozen. A frozen keyset carrying a list, a KEM key or a write key is
/// bad input (spec/wire.md §7).
fn listed_of(ks: &Keyset) -> Result<Listed, Error> {
    let frozen = ks.frozen.as_ref().map(from_schema).transpose()?;
    if frozen.is_some() && (!ks.supersedes.is_empty() || !ks.left_out.is_empty() || ks.kem_key.is_some() || ks.key.is_some()) {
        return Err(Error::Mismatch("a frozen keyset carries no list, KEM key or write key"));
    }
    Ok(Listed { epochs: ks.supersedes.iter().map(from_schema).collect::<Result<_, _>>()?, frozen })
}

/// A write to `secrets.0`: boxes put, boxes removed, history boxes put, reader boxes put
/// (spec/keys.md §4 Boxes). A removal removes a key's box and its reader boxes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SecretsWrite {
    pub boxes: BTreeMap<BoxKey, SecretBox>,
    pub removed: BTreeSet<BoxKey>,
    pub history: BTreeMap<HistoryKey, Vec<u8>>,
    pub readers: BTreeMap<BoxKey, SecretBox>,
}

impl SecretsWrite {
    /// Applies the write: removals first (they name only boxes held when it was made), then puts.
    /// Two concurrent writes apply in either order to the same state, since each removes only
    /// boxes keyed at epochs it superseded, never the other's new ones.
    pub fn apply(&self, s: &mut Secrets) {
        for k in &self.removed {
            s.boxes.remove(k);
            s.readers.remove(k);
        }
        s.boxes.extend(self.boxes.iter().map(|(k, v)| (k.clone(), v.clone())));
        s.history.extend(self.history.iter().map(|(k, v)| (k.clone(), v.clone())));
        s.readers.extend(self.readers.iter().map(|(k, v)| (k.clone(), v.clone())));
    }

    /// Appends a later write: its puts and removals win over this one's.
    pub fn extend(&mut self, other: SecretsWrite) {
        for k in other.boxes.keys().chain(other.readers.keys()) {
            self.removed.remove(k);
        }
        for k in &other.removed {
            self.boxes.remove(k);
            self.readers.remove(k);
        }
        self.boxes.extend(other.boxes);
        self.removed.extend(other.removed);
        self.history.extend(other.history);
        self.readers.extend(other.readers);
    }

    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty() && self.removed.is_empty() && self.history.is_empty() && self.readers.is_empty()
    }

    /// Records the epochs the write names in `epochs` (a received commit's delta): its box and
    /// history keys. What a rotation supersedes is its commit's (`rotated`). Establishes nothing.
    pub fn observe(&self, epochs: &mut ThingEpochs) -> Result<(), Error> {
        for k in self.history.keys() {
            epochs.role_mut(k.role).observe(from_schema(&k.epoch)?);
        }
        for k in self.boxes.keys().chain(self.readers.keys()) {
            epochs.role_mut(k.role).observe(from_schema(&k.epoch)?);
        }
        Ok(())
    }

    /// The rotations this write makes as part of a rotation commit (spec/keys.md §1 Epochs and keysets): each
    /// keyset the commit's `keys.0` write `keys` sets whose epoch this write puts a history box
    /// at, with what that keyset lists as superseded. A grant or re-seal re-writes history boxes
    /// but writes no keyset, so it makes none. Superseded epochs not below e are kept here;
    /// `RoleEpochs` drops them.
    pub fn rotation_commit(&self, keys: &KeysWrite) -> Result<Vec<(Role, Epoch, Listed)>, Error> {
        let mut out = Vec::new();
        for (r, ks) in &keys.keysets {
            if self.history.contains_key(&HistoryKey { role: *r, epoch: ks.epoch.clone() }) {
                out.push((*r, from_schema(&ks.epoch)?, listed_of(ks)?));
            }
        }
        Ok(out)
    }

    /// The held commit `commit` carrying this write (and `keys.0` write `keys`) is applied and
    /// valid: records its epochs and its rotations (spec/keys.md §9 Established and current). An invalid commit's
    /// epochs count for nothing, so it is never recorded. Establishes nothing (the caller's
    /// view does, `ThingEpochs::establish`). Returns whether a rotation recorded is new.
    pub fn rotated(&self, epochs: &mut ThingEpochs, commit: CommitId, keys: &KeysWrite) -> Result<bool, Error> {
        self.observe(epochs)?;
        let mut recorded = false;
        for (r, e, sup) in self.rotation_commit(keys)? {
            recorded |= epochs.role_mut(r).set_rotation(e, commit, sup);
        }
        Ok(recorded)
    }
}

/// Every (role, epoch) the `secrets.0` state keys (box, history and reader box keys).
fn keyed(s: &Secrets) -> Result<Vec<(Role, Epoch)>, Error> {
    s.boxes.keys().chain(s.readers.keys()).map(|k| (k.role, &k.epoch)).chain(s.history.keys().map(|k| (k.role, &k.epoch))).map(|(r, e)| Ok((r, from_schema(e)?))).collect()
}

/// Records every epoch the applied `secrets.0` state names (box and history keys). Establishes
/// nothing (spec/keys.md §9 Established and current: a box or history box names an epoch without establishing it).
pub fn observe_secrets(s: &Secrets, epochs: &mut ThingEpochs) -> Result<(), Error> {
    for (r, e) in keyed(s)? {
        epochs.role_mut(r).observe(e);
    }
    Ok(())
}

/// Held valid compaction snapshot `commit` of `secrets.0` (`s`, its pages joined) keys these
/// epochs (spec/keys.md §9 Established and current: a base of establishment). Returns whether anything changed: what
/// the caller persists.
pub fn snapshot_keyed(s: &Secrets, commit: CommitId, epochs: &mut ThingEpochs) -> Result<bool, Error> {
    let mut changed = false;
    for (r, e) in keyed(s)? {
        changed |= epochs.role_mut(r).set_snapshot(e, commit);
    }
    Ok(changed)
}

/// The entries of the `secrets.0` state `s` a compaction snapshot leaves out (spec/keys.md §9 Established and current):
/// those at an epoch not established here, names aside. A snapshot keying an epoch bases it at
/// every receiver, so it vouches only for what this node verified: a reader's history add or a
/// writer's box at an epoch no valid rotation made is left out, and the commit writing it stays
/// beside the snapshot (uncovered), never holding compaction back. Names are each holder's own
/// judgement, so a withdrawn epoch's entries are carried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Unvouched {
    pub boxes: Vec<BoxKey>,
    pub history: Vec<HistoryKey>,
}

impl Unvouched {
    pub fn is_empty(&self) -> bool {
        self.boxes.is_empty() && self.history.is_empty()
    }
}

pub fn unvouched(s: &Secrets, epochs: &ThingEpochs) -> Result<Unvouched, Error> {
    let mut based: BTreeMap<Role, BTreeMap<Epoch, crate::Provenance>> = BTreeMap::new();
    let mut vouched = |r: Role, e: &ct::Epoch| -> Result<bool, Error> {
        let e = from_schema(e)?;
        Ok(based.entry(r).or_insert_with(|| epochs.role(r).established_names_aside()).contains_key(&e))
    };
    let mut out = Unvouched::default();
    for k in s.boxes.keys().chain(s.readers.keys()) {
        if !vouched(k.role, &k.epoch)? {
            out.boxes.push(k.clone());
        }
    }
    for k in s.history.keys() {
        if !vouched(k.role, &k.epoch)? {
            out.history.push(k.clone());
        }
    }
    Ok(out)
}

/// A write to `keys.0`: a rotation's rotated roles' keysets (spec/crypto.md §3), step entries
/// and a grant's left-out records.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeysWrite {
    pub keysets: BTreeMap<Role, Keyset>,
    /// Step entries put (spec/sync-store.md §3 Step key): per sync epoch and step key, its claim
    /// epoch.
    pub steps: BTreeMap<(Epoch, [u8; 32]), Epoch>,
    /// A grant's left-out records (spec/keys.md §12 Left out): per box it leaves out, keyed as
    /// that box would be, the holder's keysets it is left out at, each with its causes.
    pub out: BTreeMap<BoxKey, BTreeMap<Epoch, BTreeSet<CommitId>>>,
}

impl KeysWrite {
    /// Applies the write as its rotations do: each keyset's listed entries removed, then its own
    /// put (spec/keys.md §1 Epochs and keysets).
    pub fn apply(&self, k: &mut Keys) {
        for (r, ks) in &self.keysets {
            let field = keysets_mut(k, *r);
            for e in &ks.supersedes {
                field.remove(e);
            }
            field.insert(ks.epoch.clone(), ks.clone());
        }
    }
}

fn keysets_mut(k: &mut Keys, role: Role) -> &mut BTreeMap<ct::Epoch, Keyset> {
    match role {
        Role::Sync => &mut k.sync,
        Role::Read => &mut k.read,
        Role::Write => &mut k.write,
        Role::Admin => &mut k.admin,
    }
}

/// The field of `keys.0` holding `role`'s keysets (spec/data-model.md §9).
pub const fn keyset_field(role: Role) -> u64 {
    match role {
        Role::Read => 0,
        Role::Write => 1,
        Role::Admin => 2,
        Role::Sync => 7,
    }
}

/// The current keysets of `role` in `keys.0`, by epoch.
pub fn keysets_of(k: &Keys, role: Role) -> &BTreeMap<ct::Epoch, Keyset> {
    match role {
        Role::Sync => &k.sync,
        Role::Read => &k.read,
        Role::Write => &k.write,
        Role::Admin => &k.admin,
    }
}
