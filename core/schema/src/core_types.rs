//! Rust types of the core aspects (spec/data-model.md §9; agility enums and the creation record:
//! spec/wire.md §3) and their typed keys. Byte lengths the spec fixes are enforced here (a wrong
//! length is a type mismatch); unknown agility cases are `UnknownCase` (parked).

use crate::codec::{Codec, Uint, mismatch, rt};
use crate::{codec_enum, codec_struct};
use crate::keys::Aspect;
use crate::path::{Path, PathError, PathErrorKind};
use crate::statics::CORE;
use osis_base::{ActorId, ActingKeyId, Ak, CommitId, CreationRecord, KeyId, Ref, Role, Value, Time, Weak};
use std::collections::{BTreeMap, BTreeSet};

/// Role aspects (spec/data-model.md §9): fixed retention, spec/commits.md §2.
pub const ROLE_ASPECTS: [&str; 6] = ["roles.0", "secrets.0", "keys.0", "actor.0", "seeds.0", "vouches.0"];

pub fn is_role_aspect(ak: &str) -> bool {
    ROLE_ASPECTS.contains(&ak)
}

/// Whether `ak` is never snapshotted (spec/commits.md §2): what the engine writes, each delta
/// read for itself and never as a state (the role timeline walks every grant write, a purge
/// request goes to a node by its `purge.0`), and keys go as they are spent.
pub fn never_compacted(ak: &str) -> bool {
    engine_written(ak)
}

/// Whether `ak` is written by the engine's flows alone, never by an app's op: a role aspect,
/// the creation record or what carries a purge request, each decoded whole and
/// judged by its own rule.
pub fn engine_written(ak: &str) -> bool {
    is_role_aspect(ak) || ak == "created.0" || ak == PURGE.as_str()
}

/// Whether `ak` is a thing's content: what a delete removes and a read of the thing counts: nothing
/// the engine writes (no record, role or purge request) and no retention rule
/// (spec/history.md §3).
pub fn is_content(ak: &str) -> bool {
    !engine_written(ak) && ak != "retention^.0"
}

/// Whether `ak` is a core schema key by its form (`Ak::core`).
pub fn is_core_key(ak: &str) -> bool {
    Ak::new(ak).is_ok_and(|a| a.core())
}

/// `created.0`: the creation record (spec/wire.md §3).
#[doc(hidden)]
impl Codec for CreationRecord {
    const CHECKS_ITSELF: bool = true;
    fn to_value(&self) -> Value {
        CreationRecord::to_value(self)
    }
    fn from_value(v: &Value) -> Result<CreationRecord, PathError> {
        CreationRecord::from_value(v).ok_or_else(|| mismatch("creation record"))
    }
}

/// An actor (spec/actors.md §1), by its ID's bytes.
impl Codec for ActorId {
    fn to_value(&self) -> Value {
        Value::bytes(self.as_bytes())
    }
    fn from_value(v: &Value) -> Result<ActorId, PathError> {
        <[u8; 32]>::from_value(v).map(ActorId::from_bytes)
    }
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
codec_struct! {
    /// A role grant; `floor`: the `n` of the key its actor reads from, granted without history (spec/keys.md
    /// §8).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Grant { 0 role: Role, 1 may_grant: bool, 2 floor: Option<Uint> }
}
codec_struct! {
    /// One data key as everyone holding the grants sees it (spec/keys.md §1); `base`: the mint
    /// admin's acting key for read it derives from (spec/keys.md §2).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct KeyRecord { 0 suite: Uint, 1 n: Uint, 2 check: [u8; 32], 3 floor: Uint, 4 base: Option<ActingKeyId> }
}
codec_struct! {
    /// A seal, by the key it holds and its actor.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct SealId { 0 key: KeyId, 1 actor: ActorId }
}
codec_struct! {
    /// `keys.0`: what a part adds to a thing's keys in the clear (spec/wire.md §7).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Keys { 0 records: BTreeMap<KeyId, KeyRecord>, 1 sealed_to: BTreeMap<SealId, BTreeSet<ActingKeyId>>, 2 carries: BTreeMap<KeyId, BTreeSet<KeyId>> }
}
codec_struct! {
    /// A history entry at one key (spec/keys.md §7): `sealed` the secrets of the keys the part's
    /// `carries` names there and the roles secrets of `roles`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct HistoryEntry { 0 nonce: [u8; 16], 1 roles: BTreeSet<KeyId>, 2 sealed: Vec<u8> }
}
codec_struct! {
    /// `secrets.0`: a part's seals, each a `sealed` value, and its
    /// history entries (spec/wire.md §7).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Secrets { 0 seals: BTreeMap<SealId, Value>, 1 history: BTreeMap<KeyId, HistoryEntry> }
}
codec_struct! {
    /// Which seal of a seed: of key `key` of actor `of`, to actor `to`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct SeedId { 0 of: ActorId, 1 key: ActingKeyId, 2 to: ActorId }
}
codec_struct! {
    /// A seal of a seed: `keys` those of its actor it is sealed to, `sealed` a `sealed` value.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SeedSeal { 0 keys: BTreeSet<ActingKeyId>, 1 sealed: Value }
}
codec_struct! {
    /// A superseded read key of an actor.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct SeedName { 0 of: ActorId, 1 key: ActingKeyId }
}
codec_struct! {
    /// What `seeds.0` hides (spec/keys.md §9): seals of seeds, and the seeds of earlier read keys.
    #[derive(Clone, Default, PartialEq, Eq)]
    pub struct Seeds { 0 seals: BTreeMap<SeedId, SeedSeal>, 1 earlier: BTreeMap<SeedName, [u8; 32]> }
}
/// Without the seeds it holds.
impl std::fmt::Debug for Seeds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Seeds").field("seals", &self.seals).field("earlier", &self.earlier.keys()).finish()
    }
}
codec_struct! {
    /// `link.0`: what the sharer of a link keeps of it (spec/links.md §1).
    #[derive(Clone, PartialEq, Eq)]
    pub struct KeptLink { 0 seed: [u8; 32], 1 target: Weak, 2 single_use: bool, 3 until: Option<Time> }
}
/// Without the seed it holds.
impl std::fmt::Debug for KeptLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeptLink").field("target", &self.target).field("single_use", &self.single_use).field("until", &self.until).finish()
    }
}
codec_struct! {
    /// What a succession's `told` hides (spec/wire.md §7): the new seeds, its causes as opened
    /// commits, the IDs of the causes that do not fit, and the actors whose roles the causes took.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct SuccessionTold { 0 seeds: Seeds, 1 commits: Vec<Vec<u8>>, 2 lacking: BTreeSet<CommitId>, 3 left_out: BTreeSet<ActorId> }
}
codec_struct! {
    /// A lowering's list: the commit IDs the lowerer received (spec/validity.md §1.7 Words).
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct CommitList { 0 commits: BTreeSet<CommitId> }
}
codec_struct! {
    /// One thing's limits at a node keeping it in a blind store, in place of the policy's.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct ThingCaps { 0 entries: Uint, 1 bytes: Uint }
}
codec_struct! {
    /// A node's entry in `caps^.0` (spec/data-model.md §9): what peers may make the node store of
    /// the units it keeps in a blind store; per-thing limits apply to each unit the thing owns.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Caps { 0 policy: BTreeMap<String, Uint>, 1 things: BTreeMap<Weak, ThingCaps> }
}
codec_struct! {
    /// A program that may use the node from elsewhere (`CLIENTS`): the hash of the secret it shows (`Secret::hash`), until when it may
    /// (`None`: for good), and the thing made for it, whose actor it is.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Client { 0 secret_hash: [u8; 32], 1 until: Option<Time>, 2 thing: Weak }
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
            crate::History::Forever => rt::enum_value(0, None),
            crate::History::AfterReplaced(d) => rt::enum_value(1, Some(Value::uint(*d))),
        }
    }
    fn from_value(v: &Value) -> Result<crate::History, PathError> {
        match v {
            Value::Enum(0, None) => Ok(crate::History::Forever),
            Value::Enum(1, p) => {
                let d: &Value = p.as_deref().ok_or_else(|| PathError::new(Path::root(), PathErrorKind::MissingPayload(1)))?;
                Uint::from_value(d).map(|d| crate::History::AfterReplaced(d.get())).map_err(|e| e.within(crate::Step::Case(1)))
            }
            _ => Err(rt::unknown_case(v)),
        }
    }
}
/// What a thing promises for replaced content of an aspect (`history`, absent: none
/// promised), the expiry a writer gives its writes there as a duration from the write (none:
/// no expiry), `final`: a writer refuses to replace a fire there, and `purge_on_replace`:
/// its writers' deltas there are purged on replace, whatever `history` says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetentionEntry {
    pub history: Option<crate::History>,
    pub expires: Option<u64>,
    pub r#final: bool,
    pub purge_on_replace: bool,
}

/// A duration that no int holds is written as the longest one does, which no writer may set (`FOREVER`: spec/history.md §3 The
/// setting), so a setting of one is refused and never kept as another.
#[doc(hidden)]
impl Codec for RetentionEntry {
    fn to_value(&self) -> Value {
        rt::struct_value(vec![(0, self.history.to_value()), (1, self.expires.map(Value::uint).to_value()), (2, self.r#final.to_value()), (3, self.purge_on_replace.to_value())])
    }
    fn from_value(v: &Value) -> Result<RetentionEntry, PathError> {
        let m = rt::struct_map(v)?;
        Ok(RetentionEntry { history: rt::field(m, 0)?, expires: rt::field::<Option<Uint>>(m, 1)?.map(Uint::get), r#final: rt::field(m, 2)?, purge_on_replace: rt::field(m, 3)? })
    }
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
    /// `retain`: a revoke from the thing retains a read-only copy unless its revoker says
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
    RetentionSetting::from_value(v).ok().filter(|s| s.rules.len() <= osis_base::format::MAX_RETENTION_ENTRIES)
}

codec_struct! {
    /// A tag's own settings.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Tag { 0 color: Option<String> }
}

/// Grants by actor (spec/data-model.md §9 `roles.0`).
pub type Grants = BTreeMap<ActorId, Grant>;
/// What `actor.0` hides: per actor, what opens its record's commitment to the thing (`osis_crypto::actor_of`). One that does not is
/// as absent.
pub type ActorNames = BTreeMap<ActorId, [u8; 32]>;
/// What `actor.0` and `seeds.0` hold: hidden values by data key (`osis_crypto::seal_hidden`).
pub type Hidden = BTreeMap<KeyId, Vec<u8>>;

/// The names of those others name as text.
pub mod names {
    pub const CREATED: &str = "created.0";
    pub const KEYS: &str = "keys.0";
    pub const ROLES: &str = "roles.0";
    pub const ACTOR: &str = "actor.0";
    pub const SEEDS: &str = "seeds.0";
    pub const VOUCHES: &str = "vouches.0";
    pub const RETENTION: &str = "retention^.0";
    pub const PURGE: &str = "purge.0";
}

pub const CREATED: Aspect<CreationRecord> = Aspect::new(names::CREATED, &CORE);
pub const ROLES: Aspect<Grants> = roles();
/// `roles.0`, read as `T`.
pub const fn roles<T>() -> Aspect<T> {
    Aspect::new(names::ROLES, &CORE)
}
/// `vouches.0`: what a vouch writes (spec/actors.md §5).
pub const VOUCHES: Aspect<Time> = Aspect::new(names::VOUCHES, &CORE);
pub const KEYS: Aspect<Keys> = Aspect::new(names::KEYS, &CORE);
pub const SECRETS: Aspect<Secrets> = Aspect::new("secrets.0", &CORE);
/// `actor.0`: the thing's actors (spec/actors.md §7), each value a hidden `ActorNames`.
pub const ACTOR: Aspect<Hidden> = Aspect::new(names::ACTOR, &CORE);
/// `seeds.0`: the seeds of the thing's actors, each value a hidden `Seeds`.
pub const SEEDS: Aspect<Hidden> = Aspect::new(names::SEEDS, &CORE);
pub const LINK: Aspect<KeptLink> = Aspect::new("link.0", &CORE);
codec_struct! {
    /// A node's dial entry (`dial.0`): its 32-byte dialable key and its URLs.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Dial { 0 key: Vec<u8>, 1 urls: Vec<String> }
}
/// `dial.0` on any thing: dial entries by node name (spec/sync-set.md §1).
pub type DialList = BTreeMap<[u8; 32], Dial>;
pub const DIAL: Aspect<DialList> = Aspect::new("dial.0", &CORE);
/// `settings^.0` on a node root: the thing holding the node's settings (spec/sync-set.md §1).
pub const SETTINGS: Aspect<Weak> = Aspect::new("settings^.0", &CORE);
/// `dial_on^.0` on a node root: the things the node keeps its dial entry on (spec/sync-set.md §1).
pub const DIAL_ON: Aspect<BTreeSet<Weak>> = Aspect::new("dial_on^.0", &CORE);
/// `caps^.0`: each node's caps, by its actor.
pub const CAPS: Aspect<BTreeMap<ActorId, Caps>> = Aspect::new("caps^.0", &CORE);
/// `clients^.0` on a node root: by the actor each client is.
pub const CLIENTS: Aspect<BTreeMap<ActorId, Client>> = Aspect::new("clients^.0", &CORE);
/// `retention^.0`: what the thing keeps of replaced content (spec/history.md §3); fixed retention.
pub const RETENTION: Aspect<RetentionSetting> = Aspect::new(names::RETENTION, &CORE);
/// `purge.0`: what carries a purge request on each thing it names; fixed retention (spec/history.md §8, §2).
pub const PURGE: Aspect<Time> = Aspect::new(names::PURGE, &CORE);
pub const NAME: Aspect<String> = Aspect::new("name.0", &CORE);
pub const BODY: Aspect<String> = Aspect::new("body.0", &CORE);
pub const TAG: Aspect<Tag> = Aspect::new("tag.0", &CORE);
/// `holds.0`: a plain set of strongs and weaks (spec/data-model.md §8).
pub const HOLDS: Aspect<BTreeSet<Ref>> = Aspect::new("holds.0", &CORE);

// ---- Notifications (`notification~0` on a node root, spec/sync-set.md §1) ----

codec_enum! {
    /// What a notification reports.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub enum NotificationKind {
        /// People took roles or keys from each other on a thing, none having seen the other do so: the user has to choose a
        /// side. It names the thing, who took and then from whom, and the commit it was done in.
        0 Fork,
        /// This node can read nothing new of a thing until somebody who writes it is online. It names the thing, and whose writes left it so.
        1 Stranded,
        /// Data from another node was refused. It names the author, the things and the commit, as far as they are known.
        2 Refused,
        /// Other users of this computer can read the store.
        3 StoreReadable,
        /// This node may no longer read a thing.
        4 LostAccess,
        /// What this node wrote counts no more, as its writer had lost the role for it. It names the commit and the things.
        5 OwnWriteInvalid,
        /// A change of osis's own on the things could not be written yet, and is tried again.
        6 Uncommitted,
        /// The first thing named holds the second, which is not here.
        7 NotHeld,
        /// A value of a thing was not of the type it was read as, and was left out.
        8 Mismatch,
        /// A large value of a thing is not all here, and was left out.
        9 Unreadable,
        /// Data of a newer version of osis waits for an update.
        10 Parked,
        /// This computer's clock or another's is off by seconds.
        11 ClockSkew,
        /// A function the app gave osis panicked.
        12 Callback,
        /// osis failed to take in data, for a fault of its own or of the storage. It tries again when opened.
        13 Fault,
        /// The last session did not close: a crash, or a power cut.
        14 Unclosed,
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
    /// What it names, as its kind says.
    pub things: Vec<Weak>,
    pub actors: Vec<ActorId>,
    pub commit: Option<CommitId>,
}

#[doc(hidden)]
impl Codec for Notification {
    // `kind` reads leniently, which the schema's typed read would refuse whole
    const CHECKS_ITSELF: bool = true;
    fn to_value(&self) -> Value {
        // a kind this build does not know is never written: written, it would be a fire of none
        let kind = self.kind.as_ref().map_or(Value::Enum(u64::MAX, None), Codec::to_value);
        rt::struct_value(vec![(0, kind), (1, self.message.to_value()), (2, self.details.to_value()), (3, Value::uint(self.count)), (4, self.first.to_value()), (5, self.last.to_value()), (6, self.things.to_value()), (7, self.actors.to_value()), (8, self.commit.to_value())])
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
        Ok(Notification { kind, message: rt::field(m, 1)?, details: rt::field(m, 2)?, count: rt::field::<Uint>(m, 3)?.get(), first: rt::field(m, 4)?, last: rt::field(m, 5)?, things: rt::field(m, 6)?, actors: rt::field(m, 7)?, commit: rt::field(m, 8)? })
    }
}

/// `notification~0` on a node root: what the node tells its user (spec/sync-set.md §1).
pub const NOTIFICATION: crate::Signal<Notification> = crate::Signal::new("notification~0", &CORE);
