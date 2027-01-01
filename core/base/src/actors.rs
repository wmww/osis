//! Actors (spec/actors.md §1, §2): what names one, its record with its first keys, and which of its keys sign. An actor is no
//! thing: it holds keys, and nothing is granted on it or written to it.

use crate::cbor::encode;
use crate::ids::{ActingKeyId, CommitId};
use crate::value::Value;
use crate::{ErrorClass, Role, hash};
use std::fmt;
use std::sync::Arc;

/// Bytes of an `ActorId`.
pub const ACTOR_ID_LEN: usize = 32;
/// Characters of its text form.
const TEXT_LEN: usize = 43;

/// An actor's identity: the hash of its record (spec/wire.md §3). `Display` and `parse` give its text form.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActorId([u8; ACTOR_ID_LEN]);

impl ActorId {
    /// The public (spec/permissions.md §1.1), as whom everybody may act: a freestanding actor whose keys everybody holds. The hash of
    /// `osis_crypto::public_record`.
    pub const PUBLIC: ActorId = ActorId([97, 176, 155, 196, 21, 85, 226, 91, 152, 97, 200, 86, 199, 112, 157, 216, 248, 167, 55, 93, 85, 199, 123, 203, 47, 98, 24, 67, 176, 45, 179, 68]);
    /// Nobody: no record hashes to it, so nothing signs as it.
    pub const NONE: ActorId = ActorId([0; ACTOR_ID_LEN]);

    pub fn is_public(&self) -> bool {
        *self == ActorId::PUBLIC
    }
    /// From its 32 bytes. Any may name an actor, perhaps none.
    pub const fn from_bytes(b: [u8; ACTOR_ID_LEN]) -> ActorId {
        ActorId(b)
    }
    pub const fn as_bytes(&self) -> &[u8; ACTOR_ID_LEN] {
        &self.0
    }
    /// Parses the 43-character text form.
    pub fn parse(s: &str) -> Result<ActorId, ActorIdParseError> {
        let bytes = (s.len() == TEXT_LEN).then(|| crate::base64url::decode(s)).flatten();
        bytes.and_then(|b| b.try_into().ok()).map(ActorId).ok_or(ActorIdParseError)
    }
}

/// Unpadded base64url; 32 bytes give 43 characters.
impl fmt::Display for ActorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::base64url::encode(&self.0))
    }
}

impl fmt::Debug for ActorId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ActorId({self})")
    }
}

impl std::str::FromStr for ActorId {
    type Err = ActorIdParseError;
    fn from_str(s: &str) -> Result<ActorId, ActorIdParseError> {
        ActorId::parse(s)
    }
}

/// Text that names no actor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActorIdParseError;
crate::impl_error!(ActorIdParseError, "invalid actor ID text form");
impl crate::Classified for ActorIdParseError {
    fn class(&self) -> ErrorClass {
        ErrorClass::BadInput
    }
}

/// What names a set of an actor's keys: the hash of the succession that gave it (spec/actors.md §2).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct SuccessionId(pub [u8; 32]);

impl SuccessionId {
    /// What names the first set of `f`, which no succession gave: no succession has it.
    pub fn first(f: &ActorId) -> SuccessionId {
        SuccessionId(f.0)
    }
}

/// How words and lists name it (spec/actors.md §5): among commits, by its hash as these by theirs.
impl From<SuccessionId> for CommitId {
    fn from(s: SuccessionId) -> CommitId {
        CommitId(s.0)
    }
}

/// An actor's record (spec/wire.md §3), which its ID hashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActorRecord {
    /// Its first keys.
    pub keys: ActingKeySet,
    pub kind: ActorKind,
    /// 32 random bytes.
    pub nonce: [u8; 32],
}

/// The kinds of actor (spec/actors.md §1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorKind {
    /// Its first keys are its keys for good: a node's own, or a link's.
    Freestanding,
    /// The actor of a thing, whose keys successions replace. `of` commits it to the thing without naming it
    /// (`osis_crypto::actor_of`).
    Owned { of: [u8; 32] },
}

const REC_KEYS: i64 = 0;
const REC_NONCE: i64 = 1;
const REC_OF: i64 = 2;

impl ActorRecord {
    pub fn to_value(&self) -> Value {
        let of = self.of().map(|of| (Value::Int(REC_OF), Value::bytes(of)));
        Value::Map([(Value::Int(REC_KEYS), self.keys.to_value()), (Value::Int(REC_NONCE), Value::bytes(&self.nonce))].into_iter().chain(of).collect())
    }
    /// Reads a record; `None` is bad input, or a key of a case not known here.
    pub fn from_value(v: &Value) -> Option<ActorRecord> {
        let Value::Map(m) = v else { return None };
        let kind = match m.get(&Value::Int(REC_OF)) {
            None => ActorKind::Freestanding,
            Some(v) => ActorKind::Owned { of: v.as_array()? },
        };
        let (keys, nonce) = (ActingKeySet::from_value(m.get(&Value::Int(REC_KEYS))?)?, m.get(&Value::Int(REC_NONCE))?.as_array()?);
        let r = ActorRecord { keys, kind, nonce };
        (m.len() == 2 + usize::from(r.of().is_some())).then_some(r)
    }
    pub fn id(&self) -> ActorId {
        ActorId(hash::hash(&encode(&self.to_value())))
    }
    /// What commits an owned one to its thing.
    pub fn of(&self) -> Option<&[u8; 32]> {
        match &self.kind {
            ActorKind::Freestanding => None,
            ActorKind::Owned { of } => Some(of),
        }
    }
}

/// One acting key of an actor (spec/crypto.md §3): the public halves of what signs as it and what is sealed to it, from one
/// seed.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActingKey(Arc<Halves>);

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Halves {
    /// Its ML-DSA-65 key, `SIGN_KEY_LEN` bytes.
    sign: Box<[u8]>,
    /// Its hybrid KEM key, `KEM_KEY_LEN` bytes.
    kem: Box<[u8]>,
    /// The hash of both.
    id: ActingKeyId,
}

/// Bytes of a `signing_key`, ML-DSA-65 (spec/wire.md §3).
pub const SIGN_KEY_LEN: usize = 1952;
/// Bytes of a `kem_key`, X25519 then ML-KEM-768 (spec/wire.md §3).
pub const KEM_KEY_LEN: usize = 1216;

impl ActingKey {
    pub fn new(sign: [u8; SIGN_KEY_LEN], kem: [u8; KEM_KEY_LEN]) -> ActingKey {
        ActingKey::made(&sign, &kem)
    }
    fn made(sign: &[u8], kem: &[u8]) -> ActingKey {
        ActingKey(Arc::new(Halves { sign: sign.into(), kem: kem.into(), id: ActingKeyId(hash::hash(&encode(&ActingKey::value(sign, kem)))) }))
    }
    fn value(sign: &[u8], kem: &[u8]) -> Value {
        let case_1 = |b: &[u8]| Value::Enum(1, Some(Box::new(Value::Bytes(b.to_vec()))));
        Value::Map([(Value::Int(0), case_1(sign)), (Value::Int(1), case_1(kem))].into_iter().collect())
    }
    pub fn sign(&self) -> &[u8] {
        &self.0.sign
    }
    pub fn kem(&self) -> &[u8] {
        &self.0.kem
    }
    /// What names it: the hash of both halves (spec/wire.md §3).
    pub fn id(&self) -> ActingKeyId {
        self.0.id
    }
    /// The `acting_key` value (spec/wire.md §3).
    pub fn to_value(&self) -> Value {
        ActingKey::value(self.sign(), self.kem())
    }
    /// Reads an `acting_key` value of the known cases and their lengths; `None` for anything else.
    pub fn from_value(v: &Value) -> Option<ActingKey> {
        let Value::Map(m) = v else { return None };
        let case_1 = |f: i64| match m.get(&Value::Int(f)) {
            Some(Value::Enum(1, Some(p))) => match p.as_ref() {
                Value::Bytes(b) => Some(b.as_slice()),
                _ => None,
            },
            _ => None,
        };
        let (sign, kem) = (case_1(0)?, case_1(1)?);
        (m.len() == 2 && sign.len() == SIGN_KEY_LEN && kem.len() == KEM_KEY_LEN).then_some(())?;
        Some(ActingKey::made(sign, kem))
    }
}

impl fmt::Debug for ActingKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ActingKey({:?})", self.id())
    }
}

/// An actor's keys (spec/crypto.md §3 Key set). A level with no key of its own has that of the level above it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ActingKeySet {
    pub admin: ActingKey,
    pub write: Option<ActingKey>,
    pub read: Option<ActingKey>,
}

const SET_ADMIN: i64 = 0;
const SET_WRITE: i64 = 1;
const SET_READ: i64 = 2;
/// Of what a succession gives alone.
const SET_TO: i64 = 3;

impl ActingKeySet {
    /// One key for every level.
    pub fn one(key: ActingKey) -> ActingKeySet {
        ActingKeySet { admin: key, write: None, read: None }
    }
    /// The key of the level of `role`; sync, which has none, reads as read.
    pub fn at(&self, role: Role) -> &ActingKey {
        let write = self.write.as_ref().unwrap_or(&self.admin);
        match role {
            Role::Admin => &self.admin,
            Role::Write => write,
            Role::Read | Role::Sync => self.read.as_ref().unwrap_or(write),
        }
    }
    /// Each key with the greatest level it is of.
    pub fn keys(&self) -> impl Iterator<Item = (Role, &ActingKey)> {
        let own = |r, k: &'_ Option<ActingKey>| k.as_ref().map(|_| r);
        let (w, r) = (own(Role::Write, &self.write), own(Role::Read, &self.read));
        std::iter::once(Role::Admin).chain(w).chain(r).map(|r| (r, self.at(r)))
    }
    /// The `key_set` value (spec/wire.md §3).
    pub fn to_value(&self) -> Value {
        let own = [(SET_ADMIN, Some(&self.admin)), (SET_WRITE, self.write.as_ref()), (SET_READ, self.read.as_ref())];
        Value::Map(own.into_iter().filter_map(|(f, k)| Some((Value::Int(f), k?.to_value()))).collect())
    }
    /// Reads a `key_set`: no key in it twice, no other field.
    pub fn from_value(v: &Value) -> Option<ActingKeySet> {
        let Value::Map(m) = v else { return None };
        let key = |f: i64| m.get(&Value::Int(f)).map(|v| ActingKey::from_value(v).ok_or(())).transpose().ok();
        let set = ActingKeySet { admin: key(SET_ADMIN)??, write: key(SET_WRITE)?, read: key(SET_READ)? };
        let (ActingKeySet { admin, write, read }, n) = (&set, set.keys().count());
        let twice = write.as_ref() == Some(admin) || read.as_ref() == Some(admin) || write.is_some() && write == read;
        (m.len() == n && !twice).then_some(set)
    }
}

/// What a succession gives its actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gives {
    /// By an admin succession: a key set, signed for with admin keys.
    Admin(ActingKeySet),
    /// By a write or a read succession: the keys for write and read, signed for with write keys; `read` `None`: that for write.
    Write { write: ActingKey, read: Option<ActingKey> },
    /// None: the actor is closed, signed for with admin keys.
    Nothing,
    /// None of its own: it hands over to another set, signed for with admin keys.
    To(SuccessionId),
}

impl Gives {
    /// Its keys, the highest first.
    pub fn keys(&self) -> Vec<&ActingKey> {
        let (admin, write, read) = self.levels();
        [admin, write, read].into_iter().flatten().collect()
    }
    fn levels(&self) -> (Option<&ActingKey>, Option<&ActingKey>, Option<&ActingKey>) {
        match self {
            Gives::Admin(ActingKeySet { admin, write, read }) => (Some(admin), write.as_ref(), read.as_ref()),
            Gives::Write { write, read } => (None, Some(write), read.as_ref()),
            Gives::Nothing | Gives::To(_) => (None, None, None),
        }
    }
    /// By level, those there are, or the set it hands over to.
    pub fn to_value(&self) -> Value {
        let (admin, write, read) = self.levels();
        let own = [(SET_ADMIN, admin), (SET_WRITE, write), (SET_READ, read)];
        let to = if let Gives::To(s) = self { Some((Value::Int(SET_TO), Value::bytes(&s.0))) } else { None };
        Value::Map(own.into_iter().filter_map(|(f, k)| Some((Value::Int(f), k?.to_value()))).chain(to).collect())
    }
    /// `None`, bad input: a key for read alone, one key twice, keys beside a set handed over to, another field.
    pub fn from_value(v: &Value) -> Option<Gives> {
        let Value::Map(m) = v else { return None };
        if let Some(s) = m.get(&Value::Int(SET_TO)) {
            return (m.len() == 1).then_some(Gives::To(SuccessionId(s.as_array()?)));
        }
        let key = |f: i64| m.get(&Value::Int(f)).map(|k| ActingKey::from_value(k).ok_or(())).transpose().ok();
        let given = match (key(SET_ADMIN)?, key(SET_WRITE)?, key(SET_READ)?) {
            (Some(admin), write, read) => Gives::Admin(ActingKeySet { admin, write, read }),
            (None, Some(write), read) => Gives::Write { write, read },
            (None, None, None) => Gives::Nothing,
            (None, None, Some(_)) => return None,
        };
        let distinct = given.keys().into_iter().collect::<std::collections::BTreeSet<_>>().len();
        (distinct == m.len()).then_some(given)
    }
}

/// Whose something signed is (spec/crypto.md §2): an actor, and the keys of it that sign, one signature each: one key,
/// or one of each rival (spec/actors.md).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SignedBy {
    pub actor: ActorId,
    /// Ascending, distinct, not empty.
    keys: Vec<ActingKeyId>,
}

impl SignedBy {
    /// `None` where `keys` is empty.
    pub fn new(actor: ActorId, keys: impl IntoIterator<Item = ActingKeyId>) -> Option<SignedBy> {
        let keys: std::collections::BTreeSet<ActingKeyId> = keys.into_iter().collect();
        (!keys.is_empty()).then(|| SignedBy { actor, keys: keys.into_iter().collect() })
    }
    /// From keys as they stand on the wire: `None` where they are none, or not ascending and distinct.
    pub fn of_sorted(actor: ActorId, keys: Vec<ActingKeyId>) -> Option<SignedBy> {
        (!keys.is_empty() && keys.is_sorted_by(|a, b| a < b)).then_some(SignedBy { actor, keys })
    }
    pub fn keys(&self) -> &[ActingKeyId] {
        &self.keys
    }
    /// `actor, [key_id+]`, two items of a structure (spec/wire.md §1 Signed).
    pub fn to_values(&self) -> [Value; 2] {
        [Value::bytes(self.actor.as_bytes()), Value::List(self.keys.iter().map(|k| Value::bytes(&k.0)).collect())]
    }
    /// `to_values` read; `None` for anything else.
    pub fn from_values(actor: &Value, keys: &Value) -> Option<SignedBy> {
        let Value::List(keys) = keys else { return None };
        let keys = keys.iter().map(|k| k.as_array().map(ActingKeyId)).collect::<Option<Vec<_>>>()?;
        SignedBy::of_sorted(ActorId(actor.as_array()?), keys)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn key(n: u8) -> ActingKey {
        ActingKey::new([n; SIGN_KEY_LEN], [n; KEM_KEY_LEN])
    }
    fn key_hex(n: u8) -> String {
        format!("a2 00 d90651 82 01 5907a0{} 01 d90651 82 01 5904c0{}", format!("{n:02x}").repeat(SIGN_KEY_LEN), format!("{n:02x}").repeat(KEM_KEY_LEN))
    }

    // spec/wire.md §3: frozen layout of both kinds; the ID is BLAKE3 of exactly these bytes
    #[test]
    fn actor_record_bytes() {
        let (nonce, of) = ("01".repeat(32), "02".repeat(32));
        let three = ActingKeySet { admin: key(9), write: Some(key(8)), read: Some(key(7)) };
        for (rec, bytes) in [
            (ActorRecord { keys: ActingKeySet::one(key(9)), kind: ActorKind::Freestanding, nonce: [1; 32] }, format!("a2 00 a1 00 {} 01 5820{nonce}", key_hex(9))),
            (ActorRecord { keys: three, kind: ActorKind::Owned { of: [2; 32] }, nonce: [1; 32] }, format!("a3 00 a3 00 {} 01 {} 02 {} 01 5820{nonce} 02 5820{of}", key_hex(9), key_hex(8), key_hex(7))),
        ] {
            let bytes = crate::hex::decode(&bytes).unwrap();
            assert_eq!(encode(&rec.to_value()), bytes);
            assert_eq!(ActorRecord::from_value(&rec.to_value()).as_ref(), Some(&rec));
            assert_eq!(rec.id().as_bytes(), blake3::hash(&bytes).as_bytes());
        }
    }

    // spec/actors.md §1: the text form is 43 characters of unpadded base64url, and no tid's
    #[test]
    fn actor_id_text() {
        let a = ActorId([0xfb; 32]);
        assert_eq!((a.to_string().len(), ActorId::parse(&a.to_string())), (43, Ok(a)));
        assert!(crate::Tid::parse(&a.to_string()).is_err());
        for bad in ["", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef", &"-".repeat(43), &"=".repeat(43)] {
            assert_eq!(ActorId::parse(bad), Err(ActorIdParseError), "{bad}");
        }
    }

    // spec/wire.md §3: a 32-byte nonce and commitment, keys of the known cases and their lengths, none twice, no other field
    #[test]
    fn actor_record_rejects() {
        let read = |fields: &[(i64, Value)]| ActorRecord::from_value(&Value::Map(fields.iter().map(|(f, v)| (Value::Int(*f), v.clone())).collect())).is_some();
        let b = |len: usize| Value::Bytes(vec![1; len]);
        let one = ActingKeySet::one(key(9)).to_value();
        assert!(read(&[(0, one.clone()), (1, b(32))]) && read(&[(0, one.clone()), (1, b(32)), (2, b(32))]));
        for bad in [vec![(0, one.clone())], vec![(1, b(32))], vec![(0, one.clone()), (1, b(31))], vec![(0, one.clone()), (1, b(32)), (2, b(31))], vec![(0, one), (1, b(32)), (3, b(32))]] {
            assert!(!read(&bad), "{} fields", bad.len());
        }
        let set = |ks: &[(i64, Value)]| read(&[(0, Value::Map(ks.iter().map(|(f, k)| (Value::Int(*f), k.clone())).collect())), (1, b(32))]);
        let [x, y, z] = [9, 8, 7].map(|n| key(n).to_value());
        assert!(set(&[(0, x.clone())]) && set(&[(0, x.clone()), (2, y.clone())]) && set(&[(0, x.clone()), (1, y.clone()), (2, z)]));
        for ks in [vec![], vec![(1, x.clone())], vec![(0, x.clone()), (3, y.clone())], vec![(0, x.clone()), (1, x.clone())], vec![(0, x.clone()), (2, x.clone())], vec![(0, x), (1, y.clone()), (2, y)]] {
            assert!(!set(&ks), "{} keys", ks.len());
        }
        let one = |alg, len| Value::Enum(alg, Some(Box::new(Value::Bytes(vec![9; len]))));
        let (sign, kem) = ((1, SIGN_KEY_LEN), (1, KEM_KEY_LEN));
        for (x, y) in [((1, SIGN_KEY_LEN - 1), kem), ((1, SIGN_KEY_LEN + 1), kem), ((2, SIGN_KEY_LEN), kem), (sign, (1, KEM_KEY_LEN - 1)), (sign, (2, KEM_KEY_LEN))] {
            let k = Value::Map([(Value::Int(0), one(x.0, x.1)), (Value::Int(1), one(y.0, y.1))].into_iter().collect());
            assert!(!set(&[(0, k)]), "{x:?} {y:?}");
        }
    }

    // spec/crypto.md §3 Key set: a level with no key of its own has that of the level above
    #[test]
    fn a_level_has_the_key_above() {
        let at = |s: &ActingKeySet| [Role::Admin, Role::Write, Role::Read].map(|r| s.at(r).clone());
        let one = ActingKeySet::one(key(1));
        assert_eq!(at(&one), [1, 1, 1].map(key));
        assert_eq!(at(&ActingKeySet { write: Some(key(2)), ..one.clone() }), [1, 2, 2].map(key));
        assert_eq!(at(&ActingKeySet { read: Some(key(3)), ..one.clone() }), [1, 1, 3].map(key));
        let all = ActingKeySet { write: Some(key(2)), read: Some(key(3)), ..one };
        assert_eq!(all.keys().map(|(r, k)| (r, k.clone())).collect::<Vec<_>>(), [(Role::Admin, key(1)), (Role::Write, key(2)), (Role::Read, key(3))]);
    }
}
