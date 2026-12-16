//! What a role commit writes of keys (`keys.0`, `secrets.0`): key IDs, what is bad input, and the role
//! it needs (spec/keys.md §1, spec/wire.md §7).

use osis_base::{Actor, Classified, ErrorClass, KeyId, Tid, Value, encode, hash::hash};
use osis_schema::codec::Codec;
use osis_schema::core_types::{BoxKey, KeyRecord, Keys, Secrets};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Breaks a rule of the layout (spec/wire.md §7).
    Malformed(&'static str),
    /// A suite this build does not know.
    Suite(u64),
    /// Asked to write what the node does not hold the means for.
    Unable(&'static str),
    Crypto(osis_crypto::Error),
}

osis_base::impl_error!(Error {
    Malformed(what) => ("malformed keys: {what}"),
    Suite(s) => ("unknown suite {s}"),
    Unable(what) => ("cannot write keys: {what}"),
    Crypto(e) => ("{e}"),
});

impl From<osis_crypto::Error> for Error {
    fn from(e: osis_crypto::Error) -> Error {
        Error::Crypto(e)
    }
}

impl Classified for Error {
    fn class(&self) -> ErrorClass {
        match self {
            Error::Malformed(_) => ErrorClass::BadInput,
            Error::Suite(_) => ErrorClass::Parked,
            Error::Unable(_) => ErrorClass::Local,
            Error::Crypto(e) => e.class(),
        }
    }
}

/// What a key's ID hashes beside its check: the record, or a derived key's base, with the thing.
/// Invariant: an ID binds the check, so a secret handed on under it is told from a false one with no
/// record held.
pub fn rest(thing: &Tid, record: &KeyRecord) -> [u8; 32] {
    match &record.base {
        Some(b) => derived_rest(thing, b),
        None => hash(&encode(&Value::List(vec![Value::bytes(thing.as_bytes()), record.to_value()]))),
    }
}

pub(crate) fn derived_rest(thing: &Tid, base: &KeyId) -> [u8; 32] {
    hash(&encode(&Value::List(vec![Value::bytes(thing.as_bytes()), Value::bytes(&base.0)])))
}

pub(crate) fn id_of(check: &[u8; 32], rest: &[u8; 32]) -> KeyId {
    KeyId(hash(&[*check, *rest].concat()))
}

/// The ID of the key of `thing` that `record` is of.
pub fn key_id(thing: &Tid, record: &KeyRecord) -> KeyId {
    id_of(&record.check, &rest(thing, record))
}

/// The ID of the key of `thing` derived at `base`, whose check is `check`.
pub fn derived_id(thing: &Tid, base: &KeyId, check: &[u8; 32]) -> KeyId {
    id_of(check, &derived_rest(thing, base))
}

/// Refuses a part that breaks a rule of its layout, `supersedes` what its commit's header says its
/// new key supersedes. `secrets` is none for a copy, which travels without it
/// (spec/sync-judgement.md §2).
pub fn well_formed(thing: &Tid, supersedes: &[KeyId], keys: &Keys, secrets: Option<&Secrets>) -> Result<(), Error> {
    let bad = |what| Err(Error::Malformed(what));
    if !supersedes.is_empty() && !keys.records.values().any(|r| r.base.is_none()) {
        return bad("superseded keys without a new one");
    }
    if keys.records.values().filter(|r| r.base.is_none()).count() > 1 {
        return bad("two new keys");
    }
    for (id, r) in &keys.records {
        if r.suite != u64::from(osis_crypto::SUITE_1) {
            return Err(Error::Suite(r.suite));
        }
        if key_id(thing, r) != *id {
            return bad("a record under another ID");
        }
        // Invariant: nothing can be sealed to an invalid key, so a thing above with a writer of this one that
        // made such a record would never rotate
        let osis_schema::core_types::KemKey::X25519MlKem768(kem) = &r.kem;
        if osis_crypto::KemPublicKey::from_slice(kem).is_err() {
            return bad("a record's public key");
        }
        if r.n == 0 || r.floor > r.n {
            return bad("a record's n and floor");
        }
        if r.base.is_some() && (r.n != 1 || r.floor != 0) {
            return bad("a derived key's record");
        }
    }
    let made = keys.records.iter().find(|(_, r)| r.base.is_none()).map(|x| x.0);
    for (b, to) in &keys.sealed_to {
        if to.is_empty() && made != Some(&b.key) || !matches!(b.actor, Actor::Thing(t) if t != Tid::PUBLIC && t != *thing) {
            return bad("what a box is sealed to");
        }
    }
    let Some(secrets) = secrets else { return Ok(()) };
    let things: BTreeSet<_> = secrets.boxes.keys().filter(|b| matches!(b.actor, Actor::Thing(t) if t != Tid::PUBLIC)).collect();
    if !things.into_iter().eq(keys.sealed_to.iter().filter(|b| !b.1.is_empty()).map(|b| b.0)) {
        return bad("boxes and what they are sealed to");
    }
    if keys.carries.keys().any(|k| !secrets.history.contains_key(k)) {
        return bad("history named and not held");
    }
    Ok(())
}

/// The actors a part's new key leaves out as closed (spec/keys.md §6): it counts only where each is.
pub fn closed(keys: &Keys) -> impl Iterator<Item = Tid> + '_ {
    keys.sealed_to.iter().filter(|b| b.1.is_empty()).filter_map(|b| b.0.actor.thing())
}

/// Whether a part needs write rather than read (spec/keys.md §1 Who adds): not where all it adds is
/// for `granted`, the actors that applied grant writes of its own commit give read or above: their boxes, and the recording of a
/// derived key for them, with its box to the mint admin and its history. `boxes` and `history`: what its
/// `secrets.0` has boxes of and history entries at.
pub fn needs_write(keys: &Keys, boxes: &BTreeSet<BoxKey>, history: &BTreeSet<KeyId>, granted: &BTreeSet<Actor>, mint_admin: Option<Tid>) -> bool {
    let frozen = |k: &KeyId| keys.records.get(k).is_some_and(|r| r.base.is_some());
    let boxes = keys.sealed_to.keys().chain(boxes);
    granted.is_empty()
        || keys.records.values().any(|r| r.base.is_none())
        || boxes.into_iter().any(|b| !granted.contains(&b.actor) && !(frozen(&b.key) && b.actor.thing() == mint_admin && mint_admin.is_some()))
        || keys.carries.keys().chain(history).any(|k| !frozen(k))
}
