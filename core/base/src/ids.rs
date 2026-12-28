//! Tids, AKs, links, node addresses and fixed-size ids (spec/data-model.md §1, §2, §6, §7, §9;
//! spec/sync-store.md §2; spec/sync-transport.md §1).

use crate::cbor::encode;
use crate::format::{MAX_AK_BYTES, TID_LEN, TID_TEXT_LEN};
use crate::value::Value;
use crate::{ErrorClass, hash};
use std::fmt;
use std::sync::Arc;

/// A thing's identity: 192 bits, minted offline when it is created. `Display` and `parse` give its
/// text form.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tid([u8; TID_LEN]);

impl Tid {
    /// The zero tid: the public (spec/permissions.md §1.1), an actor that is no thing, standing for
    /// every party. No creation record hashes to it, so nothing signs as it or holds a role on it.
    pub const PUBLIC: Tid = Tid([0; TID_LEN]);

    /// Whether this names the public.
    pub fn is_public(&self) -> bool {
        *self == Tid::PUBLIC
    }

    /// From its 24 bytes. Any bytes are a valid reference, perhaps to nothing.
    pub const fn from_bytes(b: [u8; TID_LEN]) -> Tid {
        Tid(b)
    }
    pub const fn as_bytes(&self) -> &[u8; TID_LEN] {
        &self.0
    }
    /// `osis://` plus the text form.
    pub fn to_uri(&self) -> String {
        format!("osis://{self}")
    }
    /// Parses the 32-character text form, with or without `osis://`.
    pub fn parse(s: &str) -> Result<Tid, TidParseError> {
        let s = s.strip_prefix("osis://").unwrap_or(s);
        if s.len() != TID_TEXT_LEN {
            return Err(TidParseError);
        }
        let out: [u8; TID_LEN] = crate::base64url::decode(s).and_then(|b| b.try_into().ok()).ok_or(TidParseError)?;
        Ok(Tid(out))
    }
}

/// Unpadded base64url; 24 bytes give exactly 32 characters.
impl fmt::Display for Tid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::base64url::encode(&self.0))
    }
}

impl fmt::Debug for Tid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tid({self})")
    }
}

impl std::str::FromStr for Tid {
    type Err = TidParseError;
    fn from_str(s: &str) -> Result<Tid, TidParseError> {
        Tid::parse(s)
    }
}

impl CommitId {
    /// What names the first set of keys of actor `f`, which no succession gave (spec/actors.md §2): no commit has it.
    pub fn first_set(f: &Tid) -> CommitId {
        let mut id = [0; 32];
        id.iter_mut().zip(f.as_bytes()).for_each(|(a, b)| *a = *b);
        CommitId(id)
    }
}

/// One key of an actor (spec/crypto.md §3): the public halves of what signs as it and what is sealed to it, from one
/// seed.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ActorKey(Arc<Halves>);

#[derive(PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Halves {
    /// Its ML-DSA-65 key, `SIGN_KEY_LEN` bytes.
    sign: Box<[u8]>,
    /// Its hybrid KEM key, `KEM_KEY_LEN` bytes.
    kem: Box<[u8]>,
    /// The hash of both.
    id: ActorKeyId,
}

/// Bytes of a `signing_key`, ML-DSA-65 (spec/wire.md §3).
pub const SIGN_KEY_LEN: usize = 1952;
/// Bytes of a `kem_key`, X25519 then ML-KEM-768 (spec/wire.md §3).
pub const KEM_KEY_LEN: usize = 1216;

impl ActorKey {
    pub fn new(sign: [u8; SIGN_KEY_LEN], kem: [u8; KEM_KEY_LEN]) -> ActorKey {
        ActorKey::made(&sign, &kem)
    }
    fn made(sign: &[u8], kem: &[u8]) -> ActorKey {
        ActorKey(Arc::new(Halves { sign: sign.into(), kem: kem.into(), id: ActorKeyId(hash::hash(&encode(&ActorKey::value(sign, kem)))) }))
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
    pub fn id(&self) -> ActorKeyId {
        self.0.id
    }
    /// The `actor_key` value (spec/wire.md §3).
    pub fn to_value(&self) -> Value {
        ActorKey::value(self.sign(), self.kem())
    }
    /// Reads an `actor_key` value of the known cases and their lengths; `None` for anything else.
    pub fn from_value(v: &Value) -> Option<ActorKey> {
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
        Some(ActorKey::made(sign, kem))
    }
}

impl fmt::Debug for ActorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ActorKey({:?})", self.id())
    }
}

/// An actor's keys (spec/crypto.md §3 Key set). A level with no key of its own has that of the level above it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LevelKeys {
    pub admin: ActorKey,
    pub write: Option<ActorKey>,
    pub read: Option<ActorKey>,
}

const SET_ADMIN: i64 = 0;
const SET_WRITE: i64 = 1;
const SET_READ: i64 = 2;

impl LevelKeys {
    /// One key for every level.
    pub fn one(key: ActorKey) -> LevelKeys {
        LevelKeys { admin: key, write: None, read: None }
    }
    /// The key of the level of `role`; sync, which has none, reads as read.
    pub fn at(&self, role: Role) -> &ActorKey {
        let write = self.write.as_ref().unwrap_or(&self.admin);
        match role {
            Role::Admin => &self.admin,
            Role::Write => write,
            Role::Read | Role::Sync => self.read.as_ref().unwrap_or(write),
        }
    }
    /// Each key with the greatest level it is of.
    pub fn keys(&self) -> impl Iterator<Item = (Role, &ActorKey)> {
        let own = |r, k: &'_ Option<ActorKey>| k.as_ref().map(|_| r);
        let (w, r) = (own(Role::Write, &self.write), own(Role::Read, &self.read));
        std::iter::once(Role::Admin).chain(w).chain(r).map(|r| (r, self.at(r)))
    }
    /// The `key_set` value (spec/wire.md §3).
    pub fn to_value(&self) -> Value {
        let own = [(SET_ADMIN, Some(&self.admin)), (SET_WRITE, self.write.as_ref()), (SET_READ, self.read.as_ref())];
        Value::Map(own.into_iter().filter_map(|(f, k)| Some((Value::Int(f), k?.to_value()))).collect())
    }
    /// Reads a `key_set`: no key in it twice, no other field.
    pub fn from_value(v: &Value) -> Option<LevelKeys> {
        let Value::Map(m) = v else { return None };
        let key = |f: i64| m.get(&Value::Int(f)).map(|v| ActorKey::from_value(v).ok_or(())).transpose().ok();
        let set = LevelKeys { admin: key(SET_ADMIN)??, write: key(SET_WRITE)?, read: key(SET_READ)? };
        let (LevelKeys { admin, write, read }, n) = (&set, set.keys().count());
        let twice = write.as_ref() == Some(admin) || read.as_ref() == Some(admin) || write.is_some() && write == read;
        (m.len() == n && !twice).then_some(set)
    }
}

/// Whose something signed is (spec/crypto.md §2): an actor, and the keys of it that sign, one signature each: one key,
/// or one of each rival (spec/actors.md).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SignedBy {
    pub actor: Tid,
    /// Ascending, distinct, not empty.
    keys: Vec<ActorKeyId>,
}

impl SignedBy {
    /// `None` where `keys` is empty.
    pub fn new(actor: Tid, keys: impl IntoIterator<Item = ActorKeyId>) -> Option<SignedBy> {
        let keys: std::collections::BTreeSet<ActorKeyId> = keys.into_iter().collect();
        (!keys.is_empty()).then(|| SignedBy { actor, keys: keys.into_iter().collect() })
    }
    /// From keys as they stand on the wire: `None` where they are none, or not ascending and distinct.
    pub fn of_sorted(actor: Tid, keys: Vec<ActorKeyId>) -> Option<SignedBy> {
        (!keys.is_empty() && keys.is_sorted_by(|a, b| a < b)).then_some(SignedBy { actor, keys })
    }
    pub fn keys(&self) -> &[ActorKeyId] {
        &self.keys
    }
    /// `actor, [key_id+]`, two items of a structure (spec/wire.md §1 Signed).
    pub fn to_values(&self) -> [Value; 2] {
        [Value::bytes(self.actor.as_bytes()), Value::List(self.keys.iter().map(|k| Value::bytes(&k.0)).collect())]
    }
    /// `to_values` read; `None` for anything else.
    pub fn from_values(actor: &Value, keys: &Value) -> Option<SignedBy> {
        let Value::List(keys) = keys else { return None };
        let keys = keys.iter().map(|k| k.as_array().map(ActorKeyId)).collect::<Option<Vec<_>>>()?;
        SignedBy::of_sorted(Tid(actor.as_array()?), keys)
    }
}

/// Text that is no tid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TidParseError;
crate::impl_error!(TidParseError, "invalid tid text form");
impl crate::Classified for TidParseError {
    fn class(&self) -> ErrorClass {
        ErrorClass::BadInput
    }
}

/// A thing's creation record (spec/wire.md §3): the `creation` struct of the core schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreationRecord {
    pub origin: Origin,
    /// 32 random bytes.
    pub nonce: [u8; 32],
    /// Beside a mint admin only: the wall ms the thing ends at (spec/history.md §11 Destruction). An actor ends by a
    /// succession.
    pub expires: Option<u64>,
}

/// What a creation record fixes of who may act on the thing from the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// An actor: its first keys, and what commits it to the thing it is the actor of without naming it (`osis_crypto::actor_of`);
    /// `None`: it has nothing behind it, and keeps these keys for good (spec/actors.md §1).
    Actor { keys: LevelKeys, of: Option<[u8; 32]> },
    /// Any other thing: its mint admin, an actor (spec/permissions.md §1.3).
    MintedWith(Tid),
}

const REC_ADMIN: i64 = 0;
const REC_KEYS: i64 = 1;
const REC_NONCE: i64 = 2;
const REC_EXPIRES: i64 = 3;
const REC_OF: i64 = 4;

impl CreationRecord {
    /// A thing minted with admin `admin`.
    pub fn with_admin(admin: Tid, nonce: [u8; 32]) -> CreationRecord {
        CreationRecord { origin: Origin::MintedWith(admin), nonce, expires: None }
    }
    /// An actor with these first keys and, where it is of a thing, commitment `of`.
    pub fn actor(keys: LevelKeys, of: Option<[u8; 32]>, nonce: [u8; 32]) -> CreationRecord {
        CreationRecord { origin: Origin::Actor { keys, of }, nonce, expires: None }
    }
    /// The record's value; its canonical encoding is what the tid hashes.
    pub fn to_value(&self) -> Value {
        let mut m = crate::ValueMap::new();
        match &self.origin {
            Origin::MintedWith(admin) => m.insert(Value::Int(REC_ADMIN), Value::Weak(*admin)),
            Origin::Actor { keys, of } => {
                if let Some(of) = of {
                    m.insert(Value::Int(REC_OF), Value::Bytes(of.to_vec()));
                }
                m.insert(Value::Int(REC_KEYS), keys.to_value())
            }
        };
        m.insert(Value::Int(REC_NONCE), Value::Bytes(self.nonce.to_vec()));
        if let Some(t) = self.expires {
            m.insert(Value::Int(REC_EXPIRES), Value::Int(i64::try_from(t).unwrap_or(i64::MAX)));
        }
        Value::Map(m)
    }
    /// Reads a record: exactly one of admin and keys, a 32-byte nonce, `expires` only beside
    /// admin, `of` only beside keys, no other field. `None` is bad input (an unknown key case included: callers that must park it check
    /// the enum case themselves).
    pub fn from_value(v: &Value) -> Option<CreationRecord> {
        let Value::Map(m) = v else { return None };
        let nonce: [u8; 32] = m.get(&Value::Int(REC_NONCE))?.as_array()?;
        let of: Option<[u8; 32]> = match m.get(&Value::Int(REC_OF)) {
            None => None,
            Some(v) => Some(v.as_array()?),
        };
        let origin = match (m.get(&Value::Int(REC_ADMIN)), m.get(&Value::Int(REC_KEYS))) {
            (Some(Value::Weak(admin)), None) if of.is_none() => Origin::MintedWith(*admin),
            (None, Some(k)) => Origin::Actor { keys: LevelKeys::from_value(k)?, of },
            _ => return None,
        };
        let expires = match m.get(&Value::Int(REC_EXPIRES)) {
            None => None,
            Some(Value::Int(t)) if *t >= 0 && matches!(origin, Origin::MintedWith(_)) => Some(t.unsigned_abs()),
            _ => return None,
        };
        (m.len() == 2 + usize::from(expires.is_some()) + usize::from(of.is_some())).then_some(CreationRecord { origin, nonce, expires })
    }
    pub fn nonce(&self) -> &[u8; 32] {
        &self.nonce
    }
    /// The thing's tid: the first 24 bytes of BLAKE3 of the record's encoding (spec/wire.md §3).
    pub fn tid(&self) -> Tid {
        let h = hash::hash(&encode(&self.to_value()));
        let mut b = [0u8; TID_LEN];
        for (d, s) in b.iter_mut().zip(h) {
            *d = s;
        }
        Tid(b)
    }
    /// The wall ms the thing ends at; `None`: it never expires
    /// (spec/history.md §11 Destruction). A commit's `created.0` carries it as its `expires`.
    pub fn expires(&self) -> Option<u64> {
        self.expires
    }
    /// The mint admin, where the thing is no actor.
    pub fn mint_admin(&self) -> Option<Tid> {
        match self.origin {
            Origin::MintedWith(a) => Some(a),
            Origin::Actor { .. } => None,
        }
    }
    /// What commits an actor to its thing; `None`: it has nothing behind it, or is no actor.
    pub fn of(&self) -> Option<&[u8; 32]> {
        match &self.origin {
            Origin::MintedWith(_) => None,
            Origin::Actor { of, .. } => of.as_ref(),
        }
    }
    /// An actor's first keys; `None`: the thing is no actor.
    pub fn keys(&self) -> Option<&LevelKeys> {
        match &self.origin {
            Origin::MintedWith(_) => None,
            Origin::Actor { keys, .. } => Some(keys),
        }
    }
}

/// The markers of an AK (spec/data-model.md §2), each independent of the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Markers {
    /// `+`: its writes are held in memory, never in durable commits.
    pub ephemeral: bool,
    /// `^`: writing it needs admin.
    pub admin_only: bool,
    /// `~` in place of the `.`: it has no current value; it is only written.
    pub signal: bool,
}

/// An aspect key: name segments `[a-z_][a-z0-9_]*` joined by `:`, after an optional leading
/// `:<tid>` segment; then the markers `+` (ephemeral) and `^` (admin-only); then `.` (an aspect)
/// or `~` (a signal), and the version: `name.0`, `contact:names.0`, `:<tid>:foo:bar+^.1`, `x+~0`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Ak(String);

/// Byte offsets and fields of a valid AK.
#[derive(Clone, Copy)]
struct Parsed {
    /// Start of the name segments: 0, or after the tid segment.
    names: usize,
    /// End of the name segments (the markers start here).
    end: usize,
    version: u64,
    markers: Markers,
}

const fn name_start(c: u8) -> bool {
    c.is_ascii_lowercase() || c == b'_'
}

/// The grammar of [`Ak`]; `const` so key constants are checked at build time ([`Ak::check`]).
const fn parse(s: &[u8]) -> Option<Parsed> {
    if s.len() > MAX_AK_BYTES {
        return None;
    }
    let mut rest = s;
    let mut names = 0;
    if let [b':', tail @ ..] = rest {
        let mut t = tail;
        let mut n = 0;
        while n < TID_TEXT_LEN {
            match t {
                [c, r @ ..] if c.is_ascii_alphanumeric() || *c == b'-' || *c == b'_' => t = r,
                _ => return None,
            }
            n += 1;
        }
        let [b':', r @ ..] = t else { return None };
        rest = r;
        names = TID_TEXT_LEN + 2;
    }
    // name segments: two or more after a tid segment (one alone is the core schema's)
    let mut segments = 0;
    loop {
        match rest {
            [c, r @ ..] if name_start(*c) => rest = r,
            _ => return None,
        }
        segments += 1;
        while let [c, r @ ..] = rest {
            if !(name_start(*c) || c.is_ascii_digit()) {
                break;
            }
            rest = r;
        }
        match rest {
            [b':', r @ ..] => rest = r,
            _ => break,
        }
    }
    if names != 0 && segments < 2 {
        return None;
    }
    let end = s.len() - rest.len();
    let mut ephemeral = false;
    if let [b'+', r @ ..] = rest {
        ephemeral = true;
        rest = r;
    }
    let mut admin_only = false;
    if let [b'^', r @ ..] = rest {
        admin_only = true;
        rest = r;
    }
    let signal = match rest {
        [b'.', r @ ..] => {
            rest = r;
            false
        }
        [b'~', r @ ..] => {
            rest = r;
            true
        }
        _ => return None,
    };
    // the version: decimal, no leading zero, to the end
    let mut version: u64 = 0;
    let mut digits = 0;
    while let [c, r @ ..] = rest {
        if !c.is_ascii_digit() || (digits == 1 && version == 0) {
            return None;
        }
        version = match version.checked_mul(10) {
            Some(v) => match v.checked_add((*c - b'0') as u64) {
                Some(v) => v,
                None => return None,
            },
            None => return None,
        };
        digits += 1;
        rest = r;
    }
    if digits == 0 {
        return None;
    }
    Some(Parsed { names, end, version, markers: Markers { ephemeral, admin_only, signal } })
}

impl Ak {
    pub fn new(s: impl Into<String>) -> Result<Ak, AkError> {
        let s = s.into();
        match parse(s.as_bytes()) {
            Some(_) => Ok(Ak(s)),
            None => Err(AkError),
        }
    }
    #[doc(hidden)]
    /// `s` if it is a valid AK, a signal (`~`) exactly when `signal`, else a panic: at build
    /// time in a `const` (key constants).
    pub const fn check(s: &'static str, signal: bool) -> &'static str {
        let p = parse(s.as_bytes());
        assert!(p.is_some(), "invalid aspect key");
        assert!(matches!(p, Some(p) if p.markers.signal == signal), "a `~` key is a signal key, any other a value key");
        s
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    fn parsed(&self) -> Parsed {
        // only `MIN` fails to parse: it reads as no segments, version 0, no markers
        parse(self.0.as_bytes()).unwrap_or(Parsed { names: 0, end: 0, version: 0, markers: Markers::default() })
    }
    /// The name segments (the tid segment is [`Ak::tid`]).
    pub fn segments(&self) -> impl Iterator<Item = &str> {
        let p = self.parsed();
        self.0.get(p.names..p.end).unwrap_or("").split(':').filter(|s| !s.is_empty())
    }
    /// The key up to its markers: tid and name segments (`a:b+^.1` is `a:b`).
    pub fn unmarked(&self) -> &str {
        self.0.get(..self.parsed().end).unwrap_or("")
    }
    /// The aspect version, the digits ending the key.
    pub fn version(&self) -> u64 {
        self.parsed().version
    }
    /// The leading tid segment, if any.
    pub fn tid(&self) -> Option<Tid> {
        if self.parsed().names == 0 {
            return None;
        }
        self.0.get(1..=TID_TEXT_LEN).and_then(|t| Tid::parse(t).ok())
    }
    /// A core schema key by its form: one name segment (spec/data-model.md §2), declared there or
    /// not.
    pub fn core(&self) -> bool {
        self.segments().count() == 1
    }
    /// The `+` marker: its writes are held in memory, never in durable commits.
    pub fn ephemeral(&self) -> bool {
        self.parsed().markers.ephemeral
    }
    /// The `^` marker: writing it needs admin.
    pub fn admin_only(&self) -> bool {
        self.parsed().markers.admin_only
    }
    /// The `~` marker (in place of the `.`): it has no current value; it is only written.
    pub fn signal(&self) -> bool {
        self.parsed().markers.signal
    }
    #[doc(hidden)]
    /// The markers of a valid AK's text, read from its tail (`+`, `^` and `~` occur nowhere
    /// else in one). For keys held as text (`RawKey::ak`).
    pub fn markers_of(s: &str) -> Markers {
        let b = s.as_bytes();
        let i = b.len() - b.iter().rev().take_while(|c| c.is_ascii_digit()).count();
        let signal = b.get(i.wrapping_sub(1)) == Some(&b'~');
        let i = i.saturating_sub(1);
        let admin_only = b.get(i.wrapping_sub(1)) == Some(&b'^');
        let i = i.saturating_sub(usize::from(admin_only));
        let ephemeral = b.get(i.wrapping_sub(1)) == Some(&b'+');
        Markers { ephemeral, admin_only, signal }
    }
    /// Sorts before every key, valid none: the start of a range over one thing's aspects.
    #[doc(hidden)]
    pub const MIN: Ak = Ak(String::new());
}

impl fmt::Display for Ak {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Text that is no aspect key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AkError;
crate::impl_error!(AkError, "invalid aspect key");
impl crate::Classified for AkError {
    fn class(&self) -> ErrorClass {
        ErrorClass::BadInput
    }
}

macro_rules! byte_id {
    ($(#[$doc:meta])* $name:ident, $len:expr) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub [u8; $len]);
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "("))?;
                for b in self.0.iter().take(8) {
                    write!(f, "{b:02x}")?;
                }
                write!(f, "..)")
            }
        }
    };
}

byte_id!(
    /// BLAKE3 of a whole blob (spec/crypto.md §4).
    BlobId, 32
);
byte_id!(
    /// A key of an actor by name: the hash of its public halves (spec/wire.md §3).
    ActorKeyId, 32
);
byte_id!(
    /// A read key's name: the hash of its thing and its record (spec/wire.md §7 Key ID).
    KeyId, 32
);
byte_id!(
    /// BLAKE3 of a commit header (spec/commits.md §1).
    CommitId, 32
);

/// Link to a chunk, tree node or page (spec/data-model.md §5-§6, spec/crypto.md §5): what reads
/// the blob (content hash, blob ID, suite and key) and its prefix salt, the writer's claim.
/// `Debug` hides the blob key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Link {
    /// Keyed content hash of the canonical value the subtree encodes.
    pub hash: [u8; 32],
    pub blob: BlobId,
    pub suite: u8,
    pub key: [u8; 32],
    /// The blob's prefix salt.
    pub salt: [u8; 16],
}

impl fmt::Debug for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Link({:?}, suite {}, key ..)", self.blob, self.suite)
    }
}

/// Who may purge a write: admins always may; by default only they may.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum PurgeBy {
    /// Its thing's admins.
    #[default]
    Admin = 1,
    /// Whom it is by, or an admin.
    AuthorOrAdmin = 2,
    /// Anyone who may write its thing.
    Writer = 3,
}

impl PurgeBy {
    /// Every set, smallest first.
    pub const ALL: [PurgeBy; 3] = [PurgeBy::Admin, PurgeBy::AuthorOrAdmin, PurgeBy::Writer];
    /// Its name in a schema: `admin`, `author_or_admin`, `writer`.
    pub fn name(self) -> &'static str {
        match self {
            PurgeBy::Admin => "admin",
            PurgeBy::AuthorOrAdmin => "author_or_admin",
            PurgeBy::Writer => "writer",
        }
    }
    #[doc(hidden)]
    pub fn from_id(id: u64) -> Option<PurgeBy> {
        PurgeBy::ALL.into_iter().find(|p| *p as u64 == id)
    }
    /// The `by` of a delta's header entry and of a snapshot's `Facts` (spec/wire.md §4): the set,
    /// plus 4 where the delta is purged on replace.
    #[doc(hidden)]
    pub fn to_wire(self, on_replace: bool) -> u64 {
        self as u64 + if on_replace { 4 } else { 0 }
    }
    /// `to_wire` read.
    #[doc(hidden)]
    pub fn from_wire(by: u64) -> Option<(PurgeBy, bool)> {
        let on_replace = by > 4;
        Some((PurgeBy::from_id(if on_replace { by - 4 } else { by })?, on_replace))
    }
    /// The set holds the author.
    pub fn author(self) -> bool {
        matches!(self, PurgeBy::AuthorOrAdmin | PurgeBy::Writer)
    }
    /// The set holds every writer.
    pub fn writer(self) -> bool {
        self == PurgeBy::Writer
    }
}

/// A role, ordered sync < read < write < admin. `Sync` holds and serves a thing's units and
/// reads nothing of it (spec/permissions.md §1.1).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Role {
    Sync,
    Read,
    Write,
    Admin,
}

impl Role {
    /// Every role, lowest first.
    pub const ALL: [Role; 4] = [Role::Sync, Role::Read, Role::Write, Role::Admin];
    /// The role's value in a structure and its byte in the nonce rule (spec/wire.md §1).
    pub fn id(self) -> u8 {
        match self {
            Role::Read => 0,
            Role::Write => 1,
            Role::Admin => 2,
            Role::Sync => 3,
        }
    }
    pub fn from_id(id: u64) -> Option<Role> {
        Role::ALL.into_iter().find(|r| u64::from(r.id()) == id)
    }
    /// Its name in a schema (the core schema's `role` enum): `sync`, `read`, `write`, `admin`.
    pub fn name(self) -> &'static str {
        match self {
            Role::Sync => "sync",
            Role::Read => "read",
            Role::Write => "write",
            Role::Admin => "admin",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // spec/data-model.md §1: text form is 32 chars of unpadded base64url, `osis://` optional.
    #[test]
    fn tid_text_round_trip() {
        let t = Tid::from_bytes(*b"\x00\x10\x83\x10Q\x87 \x92\x8b0\xd3\x8f\x41\x14\x93QU\x97a\x96\x9bq\xd7\x9f");
        let s = t.to_string();
        assert_eq!(s.len(), 32);
        assert_eq!(s, "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef");
        assert_eq!(Tid::parse(&s), Ok(t));
        assert_eq!(Tid::parse(&t.to_uri()), Ok(t));
        let all = Tid::from_bytes([0xff; 24]);
        assert_eq!(all.to_string(), "________________________________");
        assert_eq!(Tid::parse("________________________________"), Ok(all));
        assert!(Tid::PUBLIC.is_public() && !all.is_public());
    }

    // spec/data-model.md §1: anything but 32 base64url chars is rejected.
    #[test]
    fn tid_parse_rejects() {
        for s in ["", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcde", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefg", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcde=", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcde+", "osis:/ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef"] {
            assert_eq!(Tid::parse(s), Err(TidParseError), "{s}");
        }
    }

    fn hex(s: &str) -> Vec<u8> {
        crate::hex::decode(s).unwrap()
    }

    fn key(n: u8) -> ActorKey {
        ActorKey::new([n; SIGN_KEY_LEN], [n; KEM_KEY_LEN])
    }
    fn key_hex(n: u8) -> String {
        format!("a2 00 d90651 82 01 5907a0{} 01 d90651 82 01 5904c0{}", format!("{n:02x}").repeat(SIGN_KEY_LEN), format!("{n:02x}").repeat(KEM_KEY_LEN))
    }

    // spec/wire.md §3: frozen layout of the record forms; tid = first 24 bytes of BLAKE3 of
    // exactly these bytes, whatever they hold.
    #[test]
    fn creation_record_bytes() {
        let (admin, nonce, of) = ("07".repeat(24), "01".repeat(32), "02".repeat(32));
        let thing = CreationRecord::with_admin(Tid::from_bytes([7; 24]), [1; 32]);
        let bare = CreationRecord::actor(LevelKeys::one(key(9)), None, [1; 32]);
        let one = CreationRecord::actor(LevelKeys::one(key(9)), Some([2; 32]), [1; 32]);
        let three = CreationRecord::actor(LevelKeys { admin: key(9), write: Some(key(8)), read: Some(key(7)) }, Some([2; 32]), [1; 32]);
        for (rec, bytes) in [
            (thing.clone(), format!("a2 00 d90655 5818{admin} 02 5820{nonce}")),
            (CreationRecord { expires: Some(5), ..thing }, format!("a3 00 d90655 5818{admin} 02 5820{nonce} 03 05")),
            (bare, format!("a2 01 a1 00 {} 02 5820{nonce}", key_hex(9))),
            (one, format!("a3 01 a1 00 {} 02 5820{nonce} 04 5820{of}", key_hex(9))),
            (three, format!("a3 01 a3 00 {} 01 {} 02 {} 02 5820{nonce} 04 5820{of}", key_hex(9), key_hex(8), key_hex(7))),
        ] {
            let bytes = hex(&bytes);
            assert_eq!(encode(&rec.to_value()), bytes);
            assert_eq!(rec.tid().as_bytes()[..], blake3::hash(&bytes).as_bytes()[..24]);
            assert_eq!(CreationRecord::from_value(&rec.to_value()), Some(rec));
        }
    }

    // spec/wire.md §3: exactly one of admin and keys, a 32-byte nonce, keys of the known cases and
    // their lengths, none twice, no other field.
    #[test]
    fn creation_record_rejects() {
        assert_eq!(CreationRecord::from_value(&Value::Int(0)), None);
        let Value::Map(m) = CreationRecord::with_admin(Tid::from_bytes([7; 24]), [1; 32]).to_value() else { unreachable!() };
        let with = |f: &dyn Fn(&mut crate::ValueMap)| {
            let mut m = m.clone();
            f(&mut m);
            CreationRecord::from_value(&Value::Map(m)).is_some()
        };
        let set = |f: i64, v: Value| with(&|m| { m.insert(Value::Int(f), v.clone()); });
        assert!(set(REC_EXPIRES, Value::Int(0)));
        assert!(!set(REC_KEYS, LevelKeys::one(key(9)).to_value()), "both");
        assert!(!with(&|m| { m.remove(&Value::Int(REC_ADMIN)); }), "neither");
        for (f, v) in [(REC_NONCE, Value::Bytes(vec![1; 31])), (REC_EXPIRES, Value::Int(-1)), (REC_EXPIRES, Value::Bool(true)), (5, Value::Int(0)), (REC_OF, Value::Bytes(vec![2; 32])), (REC_ADMIN, Value::Int(0))] {
            assert!(!set(f, v.clone()), "{f} {v:?}");
        }
        assert!(!with(&|m| { m.remove(&Value::Int(REC_ADMIN)); m.insert(Value::Int(REC_KEYS), LevelKeys::one(key(9)).to_value()); m.insert(Value::Int(REC_OF), Value::Bytes(vec![2; 32])); m.insert(Value::Int(REC_EXPIRES), Value::Int(1)); }), "an actor that expires");
        let keys = |v: Value| with(&|m| { m.remove(&Value::Int(REC_ADMIN)); m.insert(Value::Int(REC_KEYS), v.clone()); m.insert(Value::Int(REC_OF), Value::Bytes(vec![2; 32])); });
        assert!(!with(&|m| { m.remove(&Value::Int(REC_ADMIN)); m.insert(Value::Int(REC_KEYS), LevelKeys::one(key(9)).to_value()); m.insert(Value::Int(REC_OF), Value::Bytes(vec![2; 31])); }), "a short commitment");
        let set = |ks: &[(i64, Value)]| keys(Value::Map(ks.iter().map(|(f, k)| (Value::Int(*f), k.clone())).collect()));
        let [a, b, c] = [9, 8, 7].map(|n| key(n).to_value());
        assert!(set(&[(0, a.clone())]) && set(&[(0, a.clone()), (2, b.clone())]) && set(&[(0, a.clone()), (1, b.clone()), (2, c.clone())]));
        for ks in [vec![], vec![(1, a.clone())], vec![(0, a.clone()), (3, b.clone())], vec![(0, a.clone()), (1, a.clone())], vec![(0, a.clone()), (2, a.clone())], vec![(0, a), (1, b.clone()), (2, b)]] {
            assert!(!set(&ks), "{} keys", ks.len());
        }
        let one = |alg, len| Value::Enum(alg, Some(Box::new(Value::Bytes(vec![9; len]))));
        let (sign, kem) = ((1, SIGN_KEY_LEN), (1, KEM_KEY_LEN));
        for (a, b) in [((1, SIGN_KEY_LEN - 1), kem), ((1, SIGN_KEY_LEN + 1), kem), ((2, SIGN_KEY_LEN), kem), (sign, (1, KEM_KEY_LEN - 1)), (sign, (2, KEM_KEY_LEN))] {
            let k = Value::Map([(Value::Int(0), one(a.0, a.1)), (Value::Int(1), one(b.0, b.1))].into_iter().collect());
            assert!(!set(&[(0, k)]), "{a:?} {b:?}");
        }
    }

    // spec/crypto.md §3 Key set: a level with no key of its own has that of the level above
    #[test]
    fn a_level_has_the_key_above() {
        let at = |s: &LevelKeys| [Role::Admin, Role::Write, Role::Read].map(|r| s.at(r).clone());
        let one = LevelKeys::one(key(1));
        assert_eq!(at(&one), [1, 1, 1].map(key));
        assert_eq!(at(&LevelKeys { write: Some(key(2)), ..one.clone() }), [1, 2, 2].map(key));
        assert_eq!(at(&LevelKeys { read: Some(key(3)), ..one.clone() }), [1, 1, 3].map(key));
        let all = LevelKeys { write: Some(key(2)), read: Some(key(3)), ..one };
        assert_eq!(all.keys().map(|(r, k)| (r, k.clone())).collect::<Vec<_>>(), [(Role::Admin, key(1)), (Role::Write, key(2)), (Role::Read, key(3))]);
    }

    // spec/wire.md §1: each enum's structure value names it, and no other value names one.
    #[test]
    fn ids_name_their_enums() {
        for r in Role::ALL {
            assert_eq!(Role::from_id(r.id().into()), Some(r));
        }
        for p in PurgeBy::ALL {
            assert_eq!(PurgeBy::from_id(p as u64), Some(p));
            assert_eq!(p.writer(), p == PurgeBy::Writer);
        }
        for k in crate::RefKind::ALL {
            assert_eq!(crate::RefKind::from_id(k.id().into()), Some(k));
        }
        // and nothing else names one
        for n in 0..8 {
            assert!(Role::from_id(n).is_none_or(|r| u64::from(r.id()) == n));
            assert!(PurgeBy::from_id(n).is_none_or(|p| p as u64 == n));
            assert!(crate::RefKind::from_id(n).is_none_or(|k| u64::from(k.id()) == n));
        }
    }

    // spec/data-model.md §2: the AK grammar and its accessors.
    #[test]
    fn ak_rules() {
        let a = Ak::new("note:body.0").unwrap();
        assert_eq!(a.segments().collect::<Vec<_>>(), ["note", "body"]);
        let m = |ephemeral, admin_only, signal| Markers { ephemeral, admin_only, signal };
        let markers = |a: &Ak| m(a.ephemeral(), a.admin_only(), a.signal());
        assert_eq!((a.version(), a.tid(), markers(&a)), (0, None, m(false, false, false)));
        let t = Tid::from_bytes([7; 24]);
        let b = Ak::new(format!(":{t}:a_1:b+^.12")).unwrap();
        assert_eq!(b.segments().collect::<Vec<_>>(), ["a_1", "b"]);
        assert_eq!((b.version(), b.tid(), markers(&b)), (12, Some(t), m(true, true, false)));
        assert_eq!(Ak::new("roles.0").unwrap().segments().count(), 1);
        assert!(Ak::new("roles.0").unwrap().core() && !a.core());
        // no tid segment: none, whatever its name's first 32 characters
        assert_eq!(Ak::new(format!("{}.0", "a".repeat(24))).unwrap().tid(), None);
        // every marker combination, each marker independent
        for e in [false, true] {
            for ad in [false, true] {
                for sg in [false, true] {
                    let k = format!("x{}{}{}3", if e { "+" } else { "" }, if ad { "^" } else { "" }, if sg { "~" } else { "." });
                    let a = Ak::new(k.as_str()).unwrap();
                    assert_eq!((markers(&a), a.version()), (m(e, ad, sg), 3), "{k}");
                    assert_eq!(a.segments().collect::<Vec<_>>(), ["x"], "{k}");
                    assert_eq!(Ak::markers_of(&k), m(e, ad, sg), "{k}");
                }
            }
        }
        assert_eq!(Ak::markers_of(":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:a+^~12"), m(true, true, true));
        for bad in ["x@~0", "x@.0", "x@~", "@~0"] {
            assert_eq!(Ak::new(bad), Err(AkError), "{bad}");
        }
        let max = format!("x.{}", u64::MAX);
        assert_eq!(Ak::new(max).unwrap().version(), u64::MAX);
        for bad in [
            "", "x", "x.", "x~", "x+", "x+~", ".0", "~0", "/x.0", "x.00", "x.01", "x~01", "x.-1", "X.0", "1x.0", "x:.0", ":x.0", "x::y.0", "x-y.0", "x^+.0", "x++.0",
            "x^^.0", "x.~0", "x~.0", "x+^", "x.0^", "x.0~", "x.0*", "x*0", "x.^", "x.0^0", "x+.0+", "x.0 ", "x.0.0", "x.18446744073709551616", "x:Y.0",
            ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.0", ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:x.0", ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:x.0", ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=:x.0",
        ] {
            assert_eq!(Ak::new(bad), Err(AkError), "{bad}");
        }
        assert!(Ak::new(":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:x:y.0").is_ok());
        assert!(Ak::new(format!("{}.0", "a".repeat(MAX_AK_BYTES - 2))).is_ok());
        assert!(Ak::new(format!("{}.0", "a".repeat(MAX_AK_BYTES - 1))).is_err());
        assert_eq!(Ak::MIN.segments().count(), 0);
    }

    // A key constant is checked at build time: `Ak::check` is a `const fn` panicking on a
    // non-AK or a key of the other kind, and every `Aspect::new`/`Signal::new` constant evaluates it.
    const CHECKED: &str = Ak::check("note:body+^.0", false);
    const CHECKED_SIGNAL: &str = Ak::check("note:ping+~0", true);
    #[test]
    #[should_panic(expected = "invalid aspect key")]
    fn ak_check_rejects() {
        assert_eq!((CHECKED, CHECKED_SIGNAL), ("note:body+^.0", "note:ping+~0"));
        let _ = Ak::check(std::hint::black_box("/note/body"), false);
    }

    #[test]
    #[should_panic(expected = "signal key")]
    fn ak_check_rejects_kind() {
        let _ = Ak::check(std::hint::black_box("note:ping~0"), false);
    }

    #[test]
    fn link_debug_hides_key() {
        let l = Link { hash: [1; 32], blob: BlobId([2; 32]), suite: 1, key: [0xab; 32], salt: [0; 16] };
        assert!(!format!("{l:?}").contains("abab"));
    }
}

/// Where to dial a node (spec/sync-transport.md §1, spec/data-model.md §9 `address`): a transport
/// URL and the 32-byte key the node must authenticate with. One type from the transport to the
/// data model: osis-schema gives it its `Codec`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Address {
    pub url: String,
    pub key: [u8; 32],
}

/// Scheme of P2P addresses (spec/sync-transport.md §3): a node dialed by its dialable key at the
/// socket addresses and through the relays the URL lists (`peer://` then items separated by
/// single spaces). The key is `Address::key`.
pub const PEER_SCHEME: &str = "peer";

/// The `peer://` URL listing `items` (spec/sync-transport.md §3).
pub fn peer_url(items: &[String]) -> String {
    format!("{PEER_SCHEME}://{}", items.join(" "))
}
