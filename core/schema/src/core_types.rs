//! Rust types of the core aspects (spec/data-model.md §9; agility enums and the creation record:
//! spec/wire.md §3) and their typed keys. Byte lengths the spec fixes are enforced here (a wrong
//! length is a type mismatch); unknown agility cases are `UnknownCase` (parked).

use crate::codec::{Codec, mismatch, rt};
use crate::{codec_enum, codec_struct};
use crate::keys::Aspect;
use crate::path::{Path, PathError, PathErrorKind};
use crate::statics::CORE;
use osis_base::{Ak, CommitId, CreationRecord, Ref, Role, Value, Time, Weak};
use std::collections::{BTreeMap, BTreeSet};

/// Role aspects (spec/data-model.md §9): fixed retention, spec/commits.md §2.
pub const ROLE_CLASS: [&str; 4] = ["roles.0", "secrets.0", "keys.0", "actor.0"];

pub fn is_role_class(ak: &str) -> bool {
    ROLE_CLASS.contains(&ak)
}

/// Whether a part on aspect `ak` is sealed, and its blob wrapped, under the roles secret of the
/// sync epoch its writer chose (spec/keys.md §7, Roles secrets): every role part, what a
/// holder judges role commits and establishes epochs by. Every holder of the thing opens them, a
/// sync holder and one with a floor included; their contents are public keys, sealed boxes and
/// entries, grants and the actor mark. Nothing else goes there.
pub fn under_roles(ak: &str) -> bool {
    is_role_class(ak)
}

/// Whether `ak` is never snapshotted (spec/commits.md §2): the role timeline walks
/// every grant write.
pub fn never_compacted(ak: &str) -> bool {
    ak == "roles.0"
}

/// The addenda aspect (spec/validity.md §2.3, Addenda).
pub const ADDENDA_AK: &str = "addenda.0";

/// Whether `ak` is the addenda aspect.
pub fn is_addenda(ak: &str) -> bool {
    ak == ADDENDA_AK
}

/// Whether `ak` is written by the engine's flows alone, never by an app's op: a role aspect,
/// the addenda or the creation record, each decoded whole and judged by its own rule.
pub fn engine_written(ak: &str) -> bool {
    is_role_class(ak) || is_addenda(ak) || ak == "created.0"
}

/// Whether `ak` is a thing's content: what a delete removes and a read of the thing counts: no
/// creation record, no role aspects, no retention rule (spec/history.md §3) and no addenda.
pub fn is_content(ak: &str) -> bool {
    !is_role_class(ak) && !is_addenda(ak) && ak != "created.0" && ak != "retention^.0"
}

/// Whether `has_content` reads `ak`: content, but `purge.0`, which only places a purge request
/// (spec/history.md §8 Purge).
pub fn counts_as_content(ak: &str) -> bool {
    is_content(ak) && ak != "purge.0"
}

/// Whether `ak` is a core schema key by its form (`Ak::core`).
pub fn is_core_key(ak: &str) -> bool {
    osis_base::Ak::new(ak).is_ok_and(|a| a.core())
}

/// One-case agility enum over a blob with an optional fixed length.
macro_rules! agility {
    ($(#[$m:meta])* $name:ident, $variant:ident, $len:expr) => {
        $(#[$m])*
        #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum $name {
            $variant(Vec<u8>),
        }
        #[doc(hidden)]
        impl Codec for $name {
            fn to_value(&self) -> Value {
                match self {
                    $name::$variant(b) => rt::enum_value(1, Some(Value::Bytes(b.clone()))),
                }
            }
            fn from_value(v: &Value) -> Result<$name, PathError> {
                match v {
                    Value::Enum(1, p) => {
                        let b: Vec<u8> = rt::payload(1, p)?;
                        let len: Option<usize> = $len;
                        if len.is_some_and(|n| n != b.len()) {
                            return Err(mismatch(concat!(stringify!($name), " of its fixed length")).within(crate::Step::Case(1)));
                        }
                        Ok($name::$variant(b))
                    }
                    _ => Err(rt::unknown_case(v)),
                }
            }
        }
    };
}

agility!(
    /// `signing_key = enum { ed25519 1 (blob) }`, 32 bytes.
    SigningKey, Ed25519, Some(32)
);
agility!(
    /// `kem_key = enum { x25519_mlkem768 1 (blob) }`, `pk_x || pk_m`, 1216 bytes.
    KemKey, X25519MlKem768, Some(1216)
);
agility!(
    /// `sealed = enum { x25519_mlkem768 1 (blob) }`, `ct_x || ct_m || AEAD`.
    Sealed, X25519MlKem768, None
);

/// `created.0`: the creation record (spec/wire.md §3).
#[doc(hidden)]
impl Codec for CreationRecord {
    const CHECKS_ITSELF: bool = true;
    fn to_value(&self) -> Value {
        CreationRecord::to_value(self)
    }
    fn from_value(v: &Value) -> Result<CreationRecord, PathError> {
        // An unknown signing_key case (ed25519 is 1) parks the thing (spec/wire.md §3).
        if let Value::Map(m) = v
            && let Some(Value::Enum(c, _)) = m.get(&Value::Int(1))
            && *c != 1
        {
            return Err(PathError::new(Path::root().push(crate::Step::Field(1)), PathErrorKind::UnknownCase(*c)));
        }
        CreationRecord::from_value(v).ok_or_else(|| mismatch("creation record"))
    }
}

codec_struct! {
    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct Epoch { 0 n: u64, 1 nonce: [u8; 32] }
}
pub use osis_base::Address;

impl Codec for Address {
    fn to_value(&self) -> Value {
        rt::struct_value(vec![(0, self.url.to_value()), (1, self.key.to_value())])
    }
    fn from_value(v: &Value) -> Result<Address, PathError> {
        let m = rt::struct_map(v)?;
        Ok(Address { url: rt::field(m, 0)?, key: rt::field(m, 1)? })
    }
}
codec_enum! {
    /// A dot's source (spec/crdt.md §2.1); a session as `Sources` encodes it (spec/crdt.md
    /// §3.2): the node's tid, then its 16-byte nonce.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum Source { 0 Commit(c: CommitId), 1 Session(s: [u8; 31]) }
}
codec_struct! {
    /// A role grant; `retain`: with `until`, its passing says retain (spec/keys.md §16,
    /// Retain); `floor`: the read n its holder reads from, granted without history
    /// (spec/keys.md §8, Floors).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Grant { 0 role: Role, 1 until: Option<Time>, 2 may_grant: bool, 3 retain: bool, 4 floor: Option<u64> }
}
codec_struct! {
    /// A keyset: epoch, KEM key, suite ID of the epoch, the epochs its rotation
    /// supersedes, names digest, the keysets of each holder its rotation left out at, and
    /// the lowerings it carries: other commits', and whether its own commit is one, a write
    /// keyset's write key (`key`), and a frozen keyset's epoch of the mint admin (spec/crypto.md §3, spec/keys.md §3 Derived and boxed roles;
    /// spec/wire.md §7; spec/sync-store.md §3).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Keyset { 0 epoch: Epoch, 1 kem_key: Option<KemKey>, 2 suite: u64, 3 supersedes: BTreeSet<Epoch>, 4 names: [u8; 32], 5 left_out: BTreeMap<Weak, BTreeMap<Epoch, BTreeSet<CommitId>>>, 6 lowerings: BTreeSet<CommitId>, 7 lowers: bool, 12 key: Option<SigningKey>, 14 frozen: Option<Epoch> }
}
codec_struct! {
    /// A sync epoch and one of its public step keys (spec/sync-store.md §3 Step key).
    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct StepKey { 0 epoch: Epoch, 1 key: [u8; 32] }
}
codec_struct! {
    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct BoxKey { 0 holder: Weak, 1 role: Role, 2 epoch: Epoch }
}
codec_struct! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SealedBox { 0 keyset: Option<Epoch>, 1 suite: u64, 2 sealed: Sealed }
}
codec_struct! {
    /// `epoch` of s; `wrap` (spec/wire.md §7).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SymmetricBox { 0 epoch: Epoch, 1 wrap: Vec<u8> }
}
codec_struct! {
    /// `keysets`: the holder's keysets it is sealed to, nested in turn (spec/keys.md §12, Seal).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct JointBox { 0 keysets: BTreeSet<Epoch>, 1 suite: u64, 2 sealed: Sealed }
}

codec_enum! {
    /// `box = enum { sealed 0 (..), symmetric 1 (..), joint 2 (..), open 3 (blob) }` (spec/keys.md
    /// §4 Boxes): `Open` the payload in clear, the public's form.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum SecretBox { 0 Sealed(b: SealedBox), 1 Symmetric(b: SymmetricBox), 2 Joint(b: JointBox), 3 Open(b: Vec<u8>) }
}
codec_struct! {
    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct HistoryKey { 0 role: Role, 1 epoch: Epoch }
}
codec_struct! {
    /// Removal frontier: the commit IDs the lowerer received (spec/validity.md §1.7 List).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Frontier { 0 commits: BTreeSet<CommitId> }
}
codec_struct! {
    /// `keys.0`: keysets per role (spec/crypto.md §3), step entries and a grant's left-out
    /// records.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Keys {
        0 read: BTreeMap<Epoch, Keyset>, 1 write: BTreeMap<Epoch, Keyset>, 2 admin: BTreeMap<Epoch, Keyset>,
        7 sync: BTreeMap<Epoch, Keyset>, 9 steps: BTreeMap<StepKey, Epoch>,
        10 out: BTreeMap<BoxKey, BTreeMap<Epoch, BTreeSet<CommitId>>>,
    }
}
codec_struct! {
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Secrets { 0 boxes: BTreeMap<BoxKey, SecretBox>, 1 history: BTreeMap<HistoryKey, Vec<u8>>, 2 readers: BTreeMap<BoxKey, SecretBox> }
}
codec_struct! {
    /// One thing's limits at a node keeping it in a blind store, in place of the policy's.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ThingCaps { 0 entries: u64, 1 bytes: u64 }
}
codec_struct! {
    /// A node's entry in `caps^.0` (spec/data-model.md §9): what peers may make the node store of
    /// the units it keeps in a blind store; per-thing limits apply to each unit the thing owns.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Caps { 0 policy: BTreeMap<String, u64>, 1 things: BTreeMap<Weak, ThingCaps> }
}
codec_struct! {
    /// One entry of `clients^.0` (spec/data-model.md §9): a thin client's secret hash and end.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Client { 0 secret_hash: [u8; 32], 1 until: Option<Time> }
}
#[doc(hidden)]
impl Codec for osis_base::PurgeBy {
    fn to_value(&self) -> Value {
        rt::enum_value(*self as u64, None)
    }
    fn from_value(v: &Value) -> Result<osis_base::PurgeBy, PathError> {
        match v {
            Value::Enum(c, None) => Self::from_id(*c).ok_or_else(|| rt::unknown_case(v)),
            _ => Err(rt::unknown_case(v)),
        }
    }
}
#[doc(hidden)]
impl Codec for crate::History {
    fn to_value(&self) -> Value {
        match self {
            crate::History::Keep { until, after } => rt::enum_value(0, Some(rt::struct_value(vec![(0, until.to_value()), (1, after.to_value())]))),
        }
    }
    fn from_value(v: &Value) -> Result<crate::History, PathError> {
        match v {
            Value::Enum(0, p) => {
                let m: &Value = p.as_deref().ok_or_else(|| PathError::new(Path::root(), PathErrorKind::MissingPayload(0)))?;
                let m = rt::struct_map(m).map_err(|e| e.within(crate::Step::Case(0)))?;
                let f = |id| rt::field::<Option<u64>>(m, id).map_err(|e| e.within(crate::Step::Case(0)));
                Ok(crate::History::Keep { until: f(0)?, after: f(1)? })
            }
            _ => Err(rt::unknown_case(v)),
        }
    }
}
codec_struct! {
    /// What a thing promises for replaced content of an aspect (`history`, absent: none
    /// promised), the expiry a writer gives its writes there as a duration from the write (none:
    /// no expiry), `final`: a writer refuses to replace a fire there, and `purge_on_replace`:
    /// its writers' deltas there are purged on replace, whatever `history` says.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct RetentionEntry { 0 history: Option<crate::History>, 1 expires: Option<u64>, 2 r#final: bool, 3 purge_on_replace: bool }
}

impl From<crate::History> for RetentionEntry {
    fn from(history: crate::History) -> RetentionEntry {
        RetentionEntry { history: Some(history), ..RetentionEntry::default() }
    }
}

impl RetentionEntry {
    /// Purge on replace alone.
    pub const PURGE_ON_REPLACE: RetentionEntry = RetentionEntry { history: None, expires: None, r#final: false, purge_on_replace: true };

    /// The expiry a write stamped at `wall` ms gets (`None` when out of range).
    pub fn expires_at(&self, wall: u64) -> Option<Option<u64>> {
        match self.expires {
            None => Some(None),
            Some(d) => wall.checked_add(d).map(Some),
        }
    }
}

codec_struct! {
    /// A thing's `retention^.0` setting: an entry by AK, `default` for every AK with no entry;
    /// `retain`: a removal from the thing retains a read-only copy unless its remover says
    /// otherwise; `history_holds_targets`: a strong in a held body of the thing's history holds
    /// its target, as a current one does.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct RetentionSetting { 0 rules: BTreeMap<Ak, RetentionEntry>, 1 retain: bool, 2 default: Option<RetentionEntry>, 3 history_holds_targets: bool }
}

impl RetentionSetting {
    /// A setting of one entry: `entry` for `ak`.
    pub fn of(ak: Ak, entry: impl Into<RetentionEntry>) -> RetentionSetting {
        BTreeMap::from([(ak, entry.into())]).into()
    }

    /// The entry governing `ak`: its own, else the default (spec/history.md §3 The setting).
    pub fn entry(&self, ak: &Ak) -> Option<&RetentionEntry> {
        self.rules.get(ak).or(self.default.as_ref())
    }
}

impl From<BTreeMap<Ak, RetentionEntry>> for RetentionSetting {
    fn from(rules: BTreeMap<Ak, RetentionEntry>) -> RetentionSetting {
        RetentionSetting { rules, ..RetentionSetting::default() }
    }
}

impl FromIterator<(Ak, RetentionEntry)> for RetentionSetting {
    fn from_iter<I: IntoIterator<Item = (Ak, RetentionEntry)>>(i: I) -> RetentionSetting {
        BTreeMap::from_iter(i).into()
    }
}

/// What `retention^.0` value `v` sets (spec/history.md §3): `None` (no setting) if it does not
/// read as the type (a key that is no AK among them) or is over the bounds.
pub fn retention_setting(v: &Value) -> Option<RetentionSetting> {
    RetentionSetting::from_value(v).ok().filter(setting_fits)
}

/// Whether `s` is within the bounds of one `retention^.0` delta.
pub fn setting_fits(s: &RetentionSetting) -> bool {
    s.rules.len() <= osis_base::format::MAX_RETENTION_ENTRIES
}

codec_struct! {
    /// A tag's own settings.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Tag { 0 color: Option<String> }
}

/// Grants by holder (spec/data-model.md §9 `roles.0`).
pub type Holders = BTreeMap<osis_base::Holder, Grant>;

/// A `roles.0` key: a weak naming a thing, or a `signing_key` value naming a key.
impl Codec for osis_base::Holder {
    fn to_value(&self) -> Value {
        match self {
            osis_base::Holder::Thing(t) => Value::Weak(*t),
            osis_base::Holder::Key(k) => k.to_value(),
        }
    }
    fn from_value(v: &Value) -> Result<Self, PathError> {
        match v {
            Value::Weak(t) => Ok(osis_base::Holder::Thing(*t)),
            v => osis_base::SignKey::from_value(v).map(osis_base::Holder::Key).ok_or_else(|| mismatch("holder")),
        }
    }
}

pub const CREATED: Aspect<CreationRecord> = Aspect::new("created.0", &CORE);
pub const ROLES: Aspect<Holders> = Aspect::new("roles.0", &CORE);
/// Removal commit ID -> what the author vouches for (spec/validity.md §2.3, Addenda).
pub type Addenda = BTreeMap<Vec<u8>, Frontier>;
pub const ADDENDA: Aspect<Addenda> = Aspect::new(ADDENDA_AK, &CORE);
pub const KEYS: Aspect<Keys> = Aspect::new("keys.0", &CORE);
pub const SECRETS: Aspect<Secrets> = Aspect::new("secrets.0", &CORE);
/// `actor.0`: whether the thing is an actor (spec/keys.md §1 Actors).
pub const ACTOR: Aspect<bool> = Aspect::new("actor.0", &CORE);
codec_struct! {
    /// A node's dial entry (`dial.0`): its 32-byte dialable key and its URLs.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Dial { 0 key: Vec<u8>, 1 urls: Vec<String> }
}
/// `dial.0` on any thing: each node's dial entry, by its node thing (spec/sync-set.md §1).
pub type DialList = BTreeMap<Weak, Dial>;
pub const DIAL: Aspect<DialList> = Aspect::new("dial.0", &CORE);
/// `settings^.0` on a node thing: the thing holding the node's settings (spec/sync-set.md §1).
pub const SETTINGS: Aspect<Weak> = Aspect::new("settings^.0", &CORE);
/// `dial_on^.0` on a node thing: the things the node keeps its dial entry on (spec/sync-set.md §1).
pub const DIAL_ON: Aspect<BTreeSet<Weak>> = Aspect::new("dial_on^.0", &CORE);
/// `caps^.0`: each node's caps, by its node thing.
pub const CAPS: Aspect<BTreeMap<Weak, Caps>> = Aspect::new("caps^.0", &CORE);
/// `clients^.0` on a node thing: by client's thing, a weak (the node thing holds each client's thing).
pub const CLIENTS: Aspect<BTreeMap<Weak, Client>> = Aspect::new("clients^.0", &CORE);
/// `retention^.0`: what the thing keeps of replaced content (spec/history.md §3); fixed retention.
pub const RETENTION: Aspect<RetentionSetting> = Aspect::new("retention^.0", &CORE);
/// `purge.0`: the delta of a purge request naming no aspect to reset; fixed retention (spec/history.md §8, §2).
pub const PURGE: Aspect<Time> = Aspect::new("purge.0", &CORE);
pub const NAME: Aspect<String> = Aspect::new("name.0", &CORE);
pub const BODY: Aspect<String> = Aspect::new("body.0", &CORE);
pub const TAG: Aspect<Tag> = Aspect::new("tag.0", &CORE);
/// `holds.0`: a plain set of strongs and weaks (spec/data-model.md §8).
pub const HOLDS: Aspect<BTreeSet<Ref>> = Aspect::new("holds.0", &CORE);

// ---- Notifications (`notification~0` on a node thing, spec/sync-set.md §1) ----

codec_enum! {
    /// The side of a fork a node takes: the removal's author's, or the removed holder's.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ForkSide { 0 Author, 1 Holder }
}
codec_enum! {
    /// Why data from another node was refused.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Refusal { 0 Malformed, 1 DoubleSigned, 2 CollidingRecord }
}
codec_enum! {
    /// What about the local store: a file others can read, a commit set aside for a fault (tried
    /// again at the next open), the last session ended without closing.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum StoreReport { 0 Readable, 1 Fault, 2 Unclosed }
}
codec_struct! {
    /// A fork found: `author` removed `holder` on `target` in write `op` of `commit`; `side`: the
    /// side this node took.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ForkFound { 0 target: Weak, 1 author: Weak, 2 holder: osis_base::Holder, 3 commit: CommitId, 4 op: u64, 5 side: Option<ForkSide> }
}
codec_enum! {
    /// What a party did at a current read epoch a stranded node lacks (spec/sync-status.md §3):
    /// wrote the box there that opens nothing, removed the box there, or rotated to the epoch
    /// boxing the node nothing.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum StrandAct { 0 BadBox, 1 RemovedBox, 2 LeftOut }
}
codec_struct! {
    /// A party whose signed write stranded a node, and what it did.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub struct StrandedBy { 0 party: Weak, 1 did: StrandAct }
}
codec_struct! {
    /// Stranded on `thing`; `by`: whose writes stranded it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Stranded { 0 thing: Weak, 1 by: BTreeSet<StrandedBy> }
}
codec_struct! {
    /// A thing (`lost_access`, `mismatch`, `unreadable`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct About { 0 thing: Weak }
}
codec_struct! {
    /// Data from another node refused; `author` where the commit names one.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Refused { 0 reason: Refusal, 1 author: Option<Weak>, 2 things: BTreeSet<Weak>, 3 commit: Option<CommitId> }
}
codec_struct! {
    /// About the local store.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct StoreNote { 0 reason: StoreReport, 1 things: BTreeSet<Weak>, 2 commit: Option<CommitId> }
}
codec_struct! {
    /// A commit of this node turned invalid after it was written.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct OwnWriteInvalid { 0 commit: CommitId, 1 things: BTreeSet<Weak> }
}
codec_struct! {
    /// Things a note names.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Things { 0 things: BTreeSet<Weak> }
}
codec_struct! {
    /// `thing` holds a strong to `target`, which this node does not hold.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct NotHeld { 0 thing: Weak, 1 target: Weak }
}
codec_struct! {
    /// A commit of a newer format, waiting.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Parked { 0 things: BTreeSet<Weak>, 1 commit: Option<CommitId>, 2 author: Option<Weak> }
}
codec_enum! {
    /// What a notification reports, with what it names (schema/core.osis `notification_kind`).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum NotificationKind {
        0 Fork(x: ForkFound),
        1 Stranded(x: Stranded),
        2 Refused(x: Refused),
        3 Store(x: StoreNote),
        4 LostAccess(x: About),
        5 OwnWriteInvalid(x: OwnWriteInvalid),
        6 Uncommitted(x: Things),
        7 NotHeld(x: NotHeld),
        8 Mismatch(x: About),
        9 Unreadable(x: About),
        10 Parked(x: Parked),
        11 ClockSkew,
        12 Callback,
    }
}

impl NotificationKind {
    /// Its case ID.
    pub fn case(&self) -> u64 {
        match self.to_value() {
            Value::Enum(c, _) => c,
            _ => 0,
        }
    }
}

/// One notification: the first occurrence, how many it covers (`count`, from `first` to `last`),
/// `message` for a person, `details` for a developer. `kind` is `None` for a kind this build does
/// not know (a newer one): the rest still reads (spec/versioning.md §5: that path reads as absent).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub kind: Option<NotificationKind>,
    pub message: String,
    pub details: String,
    pub count: u64,
    pub first: Time,
    pub last: Time,
}

#[doc(hidden)]
impl Codec for Notification {
    // `kind` reads leniently, which the schema's typed read would refuse whole
    const CHECKS_ITSELF: bool = true;
    fn to_value(&self) -> Value {
        // a kind this build does not know is never written: written, it would be a fire of none
        let kind = self.kind.as_ref().map_or(Value::Enum(u64::MAX, None), Codec::to_value);
        rt::struct_value(vec![(0, kind), (1, self.message.to_value()), (2, self.details.to_value()), (3, self.count.to_value()), (4, self.first.to_value()), (5, self.last.to_value())])
    }
    fn from_value(v: &Value) -> Result<Notification, PathError> {
        let m = rt::struct_map(v)?;
        let kind = match m.get(&Value::Int(0)) {
            Some(k @ Value::Enum(c, _)) => match NotificationKind::from_value(k) {
                Ok(k) => Some(k),
                Err(e) if e.kind == PathErrorKind::UnknownCase(*c) && e.path == Path::root() => None,
                Err(e) => return Err(e.within(crate::Step::Field(0))),
            },
            Some(_) => return Err(mismatch("enum").within(crate::Step::Field(0))),
            None => return Err(PathError::new(Path::root(), PathErrorKind::MissingField(0))),
        };
        Ok(Notification { kind, message: rt::field(m, 1)?, details: rt::field(m, 2)?, count: rt::field(m, 3)?, first: rt::field(m, 4)?, last: rt::field(m, 5)? })
    }
}

/// `notification~0` on a node thing: what the node tells its user (spec/sync-set.md §1).
pub const NOTIFICATION: crate::Signal<Notification> = crate::Signal::new("notification~0", &CORE);
