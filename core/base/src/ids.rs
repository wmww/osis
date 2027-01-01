//! Tids, creation records, AKs, links, node addresses and fixed-size ids (spec/data-model.md §1, §2, §6, §7, §9;
//! spec/sync-store.md §2; spec/sync-transport.md §1).

use crate::cbor::encode;
use crate::format::{MAX_AK_BYTES, TID_LEN, TID_TEXT_LEN};
use crate::actors::ActorId;
use crate::value::Value;
use crate::{ErrorClass, hash};
use std::fmt;

/// A thing's identity, given as it is created, with nobody asked. Its text form is 32 characters, often written after `osis://`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tid([u8; TID_LEN]);

impl Tid {
    /// From its 24 bytes. Any bytes are a valid reference, perhaps to nothing.
    pub const fn from_bytes(b: [u8; TID_LEN]) -> Tid {
        Tid(b)
    }
    /// Its 24 bytes.
    pub const fn as_bytes(&self) -> &[u8; TID_LEN] {
        &self.0
    }
    /// `osis://` plus the text form.
    pub fn to_uri(&self) -> String {
        format!("osis://{self}")
    }
    /// Parses the 32-character text form, with or without `osis://`.
    pub fn parse(s: &str) -> Result<Tid, ParseError> {
        let s = s.strip_prefix("osis://").unwrap_or(s);
        if s.len() != TID_TEXT_LEN {
            return Err(NO_TID);
        }
        let out: [u8; TID_LEN] = crate::base64url::decode(s).and_then(|b| b.try_into().ok()).ok_or(NO_TID)?;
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
    type Err = ParseError;
    fn from_str(s: &str) -> Result<Tid, ParseError> {
        Tid::parse(s)
    }
}

/// Text that is no thing's ID, actor's ID or aspect name, as was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub(crate) &'static str);
const NO_TID: ParseError = ParseError("a thing's ID");
const NO_AK: ParseError = ParseError("an aspect's name");
impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not {}", self.0)
    }
}
impl std::error::Error for ParseError {}
impl crate::Classified for ParseError {
    fn class(&self) -> ErrorClass {
        ErrorClass::BadInput
    }
}

/// A thing's creation record (spec/wire.md §3): the `creation` struct of the core schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreationRecord {
    /// The mint admin (spec/permissions.md §1.3).
    pub admin: ActorId,
    /// 32 random bytes.
    pub nonce: [u8; 32],
    /// The wall ms the thing ends at (spec/history.md §11 Destruction); `None`: it never expires. A commit's `created.0`
    /// carries it as its `expires`.
    pub expires: Option<u64>,
}

const REC_ADMIN: i64 = 0;
const REC_NONCE: i64 = 1;
const REC_EXPIRES: i64 = 2;

impl CreationRecord {
    /// A thing minted with admin `admin`.
    pub fn new(admin: ActorId, nonce: [u8; 32]) -> CreationRecord {
        CreationRecord { admin, nonce, expires: None }
    }
    /// The record's value; its canonical encoding is what the tid hashes.
    pub fn to_value(&self) -> Value {
        let expires = self.expires.map(|t| (Value::Int(REC_EXPIRES), Value::Int(i64::try_from(t).unwrap_or(i64::MAX))));
        Value::Map([(Value::Int(REC_ADMIN), Value::bytes(self.admin.as_bytes())), (Value::Int(REC_NONCE), Value::bytes(&self.nonce))].into_iter().chain(expires).collect())
    }
    /// Reads a record; `None` is bad input.
    pub fn from_value(v: &Value) -> Option<CreationRecord> {
        let Value::Map(m) = v else { return None };
        let admin = ActorId::from_bytes(m.get(&Value::Int(REC_ADMIN))?.as_array()?);
        let nonce: [u8; 32] = m.get(&Value::Int(REC_NONCE))?.as_array()?;
        let expires = match m.get(&Value::Int(REC_EXPIRES)) {
            None => None,
            Some(Value::Int(t)) if *t >= 0 => Some(t.unsigned_abs()),
            _ => return None,
        };
        (m.len() == 2 + usize::from(expires.is_some())).then_some(CreationRecord { admin, nonce, expires })
    }
    /// The thing's tid: the first 24 bytes of BLAKE3 of the record's encoding (spec/wire.md §3).
    pub fn tid(&self) -> Tid {
        let h = hash::hash(&encode(&self.to_value()));
        let mut b = [0u8; TID_LEN];
        b.iter_mut().zip(h).for_each(|(d, s)| *d = s);
        Tid(b)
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
    /// The name `s`.
    pub fn new(s: impl Into<String>) -> Result<Ak, ParseError> {
        let s = s.into();
        match parse(s.as_bytes()) {
            Some(_) => Ok(Ak(s)),
            None => Err(NO_AK),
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
    /// Its text.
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
    /// Whether it is one of osis's own, which have one segment.
    pub fn core(&self) -> bool {
        self.segments().count() == 1
    }
    /// The `+` marker: what is written there is held in memory, never stored.
    pub fn ephemeral(&self) -> bool {
        self.parsed().markers.ephemeral
    }
    /// The `^` marker: writing it needs admin.
    pub fn admin_only(&self) -> bool {
        self.parsed().markers.admin_only
    }
    /// The `~` marker (in place of the `.`): it is a signal, which has no current value and is fired.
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
    ActingKeyId, 32
);
byte_id!(
    /// A data key's name: the hash of its thing and its record (spec/wire.md §7 Key ID).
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

/// What an actor may do with a thing. Each role may do what those before it may.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Role {
    /// Keep the thing and pass it on, unable to read any of it: for a server.
    Sync,
    /// Read it, with the history it keeps, and see who has which role.
    Read,
    /// Write its aspects and fire its signals, and act as its actors.
    Write,
    /// Give and take roles, write the aspects marked `^`, purge anybody's writes, and destroy it.
    Admin,
}

impl Role {
    /// Every role, lowest first.
    pub const ALL: [Role; 4] = [Role::Sync, Role::Read, Role::Write, Role::Admin];
    /// The role's value in a structure and its byte in the nonce rule (spec/wire.md §1).
    #[doc(hidden)]
    pub fn id(self) -> u8 {
        match self {
            Role::Read => 0,
            Role::Write => 1,
            Role::Admin => 2,
            Role::Sync => 3,
        }
    }
    /// `id` read.
    #[doc(hidden)]
    pub fn from_id(id: u64) -> Option<Role> {
        Role::ALL.into_iter().find(|r| u64::from(r.id()) == id)
    }
    /// Its name: `sync`, `read`, `write`, `admin`.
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
    }

    // spec/data-model.md §1: anything but 32 base64url chars is rejected.
    #[test]
    fn tid_parse_rejects() {
        for s in ["", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcde", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefg", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcde=", "ABCDEFGHIJKLMNOPQRSTUVWXYZabcde+", "osis:/ABCDEFGHIJKLMNOPQRSTUVWXYZabcdef"] {
            assert_eq!(Tid::parse(s), Err(NO_TID), "{s}");
        }
    }

    fn hex(s: &str) -> Vec<u8> {
        crate::hex::decode(s).unwrap()
    }

    // spec/wire.md §3: frozen layout of the record; tid = first 24 bytes of BLAKE3 of exactly these bytes
    #[test]
    fn creation_record_bytes() {
        let (admin, nonce) = ("07".repeat(32), "01".repeat(32));
        let thing = CreationRecord::new(ActorId::from_bytes([7; 32]), [1; 32]);
        for (rec, bytes) in [
            (thing.clone(), format!("a2 00 5820{admin} 01 5820{nonce}")),
            (CreationRecord { expires: Some(5), ..thing }, format!("a3 00 5820{admin} 01 5820{nonce} 02 05")),
        ] {
            let bytes = hex(&bytes);
            assert_eq!(encode(&rec.to_value()), bytes);
            assert_eq!(rec.tid().as_bytes()[..], blake3::hash(&bytes).as_bytes()[..24]);
            assert_eq!(CreationRecord::from_value(&rec.to_value()), Some(rec));
        }
    }

    // spec/wire.md §3: an admin, a 32-byte nonce, no other field but an expiry
    #[test]
    fn creation_record_rejects() {
        assert_eq!(CreationRecord::from_value(&Value::Int(0)), None);
        let Value::Map(m) = CreationRecord::new(ActorId::from_bytes([7; 32]), [1; 32]).to_value() else { unreachable!() };
        let with = |f: &dyn Fn(&mut crate::ValueMap)| {
            let mut m = m.clone();
            f(&mut m);
            CreationRecord::from_value(&Value::Map(m)).is_some()
        };
        let set = |f: i64, v: Value| with(&|m| { m.insert(Value::Int(f), v.clone()); });
        assert!(set(REC_EXPIRES, Value::Int(0)));
        assert!(!with(&|m| { m.remove(&Value::Int(REC_ADMIN)); }), "no admin");
        for (f, v) in [(REC_NONCE, Value::Bytes(vec![1; 31])), (REC_EXPIRES, Value::Int(-1)), (REC_EXPIRES, Value::Bool(true)), (3, Value::Int(0)), (REC_ADMIN, Value::Bytes(vec![7; 24]))] {
            assert!(!set(f, v.clone()), "{f} {v:?}");
        }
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
            assert_eq!(Ak::new(bad), Err(NO_AK), "{bad}");
        }
        let max = format!("x.{}", u64::MAX);
        assert_eq!(Ak::new(max).unwrap().version(), u64::MAX);
        for bad in [
            "", "x", "x.", "x~", "x+", "x+~", ".0", "~0", "/x.0", "x.00", "x.01", "x~01", "x.-1", "X.0", "1x.0", "x:.0", ":x.0", "x::y.0", "x-y.0", "x^+.0", "x++.0",
            "x^^.0", "x.~0", "x~.0", "x+^", "x.0^", "x.0~", "x.0*", "x*0", "x.^", "x.0^0", "x+.0+", "x.0 ", "x.0.0", "x.18446744073709551616", "x:Y.0",
            ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.0", ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:x.0", ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:x.0", ":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=:x.0",
        ] {
            assert_eq!(Ak::new(bad), Err(NO_AK), "{bad}");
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
