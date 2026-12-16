//! The client port's values (notes/client-port.md §2): how the method table's arguments and
//! results, write ops, read results, origins and commits travel as untyped `Value`s, and how an
//! API error maps onto a Reply's outcome and back (spec/wire.md §11.2 Outcome error codes). One
//! `Form` per type, used by both sides.

use crate::actor::Grantee;
use crate::core::ForkSide;
use crate::commit_id::{CommitFrom, CommitId, CommitPos};
use crate::commits::{Address, Body, Commit, CommitEvent, CommitKind, CommitPage, CommitQuery, NotUndoableReason, Part, Scope};
use crate::error::{Error, Result};
use crate::read::{Grant, Grants, Stamp};
use crate::share::{ActorKind, ActorRole, GrantOpts, Link, LinkId, LinkInfo, Reads, SetRoleOpts};
use crate::backlinks::{Backlink, BacklinkPage, BacklinkQuery};
use crate::clients::{Client, ClientSecret};
use crate::forks::{Fork, ForkId};
use crate::syncing::{Status, SyncScope, SyncState, ThingSync};
use crate::watch::{DerivedFrom, Origin};
use crate::write::{Expiry, WriteOp};
use osis_base::{Actor, ActorKeys, Ak, CommitId as RawCommitId, CreationRecord, RefKind, Role, Tid, Time, Ts, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_proto::api::{ApiCode, Outcome};
use osis_schema::{Codec, Path, PurgeBy, Step};
use std::time::Duration;

/// A method row's argument list or result as it travels (`port::serve::row`,
/// `ReadOnly::forward`), and every value inside one: one encoder and one decoder per type, used
/// by both sides, so a row is its API call with nothing hand-written per side.
pub(crate) trait Form: Sized {
    fn to_wire(&self) -> Value;
    fn from_wire(v: Value) -> Result<Self>;
}

/// What a malformed argument is.
pub(crate) fn bad(what: &str) -> Error {
    Error::Invalid(format!("malformed {what}"))
}

pub(crate) fn list(v: Value, what: &str) -> Result<Vec<Value>> {
    match v {
        Value::List(l) => Ok(l),
        _ => Err(bad(what)),
    }
}

/// `x*` as exactly `N` values.
fn args<const N: usize>(a: Vec<Value>, what: &str) -> Result<[Value; N]> {
    <[Value; N]>::try_from(a).map_err(|_| bad(what))
}

/// `[x*]` as exactly `N` values.
pub(crate) fn fixed<const N: usize>(v: Value, what: &str) -> Result<[Value; N]> {
    args(list(v, what)?, what)
}

/// `[case, x*]`: the case and the rest.
fn tagged(v: Value, what: &str) -> Result<(u64, Vec<Value>)> {
    let mut a = list(v, what)?.into_iter();
    let case = a.next().and_then(|c| c.as_uint()).ok_or_else(|| bad(what))?;
    Ok((case, a.collect()))
}

pub(crate) fn uint(v: &Value, what: &str) -> Result<u64> {
    v.as_uint().ok_or_else(|| bad(what))
}

/// A size limit (a too-large outcome's, a too-large push's); one past `usize` as the largest.
pub(crate) fn limit_of(v: &Value) -> usize {
    v.as_uint().map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX))
}

impl Form for Value {
    fn to_wire(&self) -> Value {
        self.clone()
    }
    fn from_wire(v: Value) -> Result<Value> {
        Ok(v)
    }
}

impl Form for () {
    fn to_wire(&self) -> Value {
        Value::List(Vec::new())
    }
    fn from_wire(v: Value) -> Result<()> {
        fixed::<0>(v, "nothing").map(drop)
    }
}

impl Form for bool {
    fn to_wire(&self) -> Value {
        Value::Bool(*self)
    }
    fn from_wire(v: Value) -> Result<bool> {
        match v {
            Value::Bool(b) => Ok(b),
            _ => Err(bad("bool")),
        }
    }
}

/// An index or count.
impl Form for usize {
    fn to_wire(&self) -> Value {
        Value::uint(*self as u64)
    }
    fn from_wire(v: Value) -> Result<usize> {
        usize::try_from(uint(&v, "index")?).map_err(|_| bad("index"))
    }
}

impl Form for u64 {
    fn to_wire(&self) -> Value {
        Value::uint(*self)
    }
    fn from_wire(v: Value) -> Result<u64> {
        uint(&v, "number")
    }
}

impl Form for String {
    fn to_wire(&self) -> Value {
        Value::Str(self.clone())
    }
    fn from_wire(v: Value) -> Result<String> {
        match v {
            Value::Str(s) => Ok(s),
            _ => Err(bad("text")),
        }
    }
}

/// An aspect's place in a write's key table.
impl Form for u32 {
    fn to_wire(&self) -> Value {
        Value::uint(u64::from(*self))
    }
    fn from_wire(v: Value) -> Result<u32> {
        u32::try_from(uint(&v, "key index")?).map_err(|_| bad("key index"))
    }
}

/// In milliseconds.
impl Form for Duration {
    fn to_wire(&self) -> Value {
        Value::uint(u64::try_from(self.as_millis()).unwrap_or(u64::MAX))
    }
    fn from_wire(v: Value) -> Result<Duration> {
        uint(&v, "duration").map(Duration::from_millis)
    }
}

/// A tid in a structure (spec/wire.md §1): a 15-byte byte string.
impl Form for Tid {
    fn to_wire(&self) -> Value {
        Value::bytes(self.as_bytes())
    }
    fn from_wire(v: Value) -> Result<Tid> {
        v.as_array().map(Tid::from_bytes).ok_or_else(|| bad("tid"))
    }
}

/// As `roles.0` names an actor.
impl Form for Actor {
    fn to_wire(&self) -> Value {
        Codec::to_value(self)
    }
    fn from_wire(v: Value) -> Result<Actor> {
        Codec::from_value(&v).map_err(|_| bad("actor"))
    }
}

/// `[actor, Opt(public keys)]`
impl Form for Grantee {
    fn to_wire(&self) -> Value {
        (self.actor, self.keys.as_ref().map(ActorKeys::to_value)).to_wire()
    }
    fn from_wire(v: Value) -> Result<Grantee> {
        let (actor, keys): (_, Option<Value>) = Form::from_wire(v)?;
        let keys = keys.map(|k| ActorKeys::from_value(&k).ok_or_else(|| bad("key actor"))).transpose()?;
        Ok(Grantee { actor, keys })
    }
}

impl Form for Role {
    fn to_wire(&self) -> Value {
        Value::uint(u64::from(self.id()))
    }
    fn from_wire(v: Value) -> Result<Role> {
        Role::from_id(uint(&v, "role")?).ok_or_else(|| bad("role"))
    }
}

impl Form for PurgeBy {
    fn to_wire(&self) -> Value {
        Value::uint(*self as u64)
    }
    fn from_wire(v: Value) -> Result<PurgeBy> {
        PurgeBy::from_id(uint(&v, "purge by")?).ok_or_else(|| bad("purge by"))
    }
}

impl Form for CreationRecord {
    fn to_wire(&self) -> Value {
        self.to_value()
    }
    fn from_wire(v: Value) -> Result<CreationRecord> {
        CreationRecord::from_value(&v).ok_or_else(|| bad("creation record"))
    }
}

impl Form for Ak {
    fn to_wire(&self) -> Value {
        Value::Str(self.as_str().to_string())
    }
    fn from_wire(v: Value) -> Result<Ak> {
        Ak::new(&String::from_wire(v)?).map_err(|_| bad("aspect key"))
    }
}

impl Form for RawCommitId {
    fn to_wire(&self) -> Value {
        Value::Bytes(self.0.to_vec())
    }
    fn from_wire(v: Value) -> Result<RawCommitId> {
        let b: [u8; 32] = v.as_bytes().and_then(|b| b.try_into().ok()).ok_or_else(|| bad("commit id"))?;
        Ok(RawCommitId(b))
    }
}

impl Form for CommitId {
    fn to_wire(&self) -> Value {
        self.0.to_wire()
    }
    fn from_wire(v: Value) -> Result<CommitId> {
        RawCommitId::from_wire(v).map(CommitId)
    }
}

/// Wall ms.
impl Form for Time {
    fn to_wire(&self) -> Value {
        Value::uint(self.0)
    }
    fn from_wire(v: Value) -> Result<Time> {
        uint(&v, "time").map(Time)
    }
}

impl Form for Ts {
    fn to_wire(&self) -> Value {
        Value::uint(self.to_u64())
    }
    fn from_wire(v: Value) -> Result<Ts> {
        Ts::from_u64(uint(&v, "timestamp")?).ok_or_else(|| bad("timestamp"))
    }
}

/// `Opt(x)`: `[]` or `[x]`.
impl<T: Form> Form for Option<T> {
    fn to_wire(&self) -> Value {
        Value::List(self.iter().map(T::to_wire).collect())
    }
    fn from_wire(v: Value) -> Result<Option<T>> {
        let mut l = list(v, "option")?;
        match l.len() {
            0 => Ok(None),
            1 => l.pop().map(T::from_wire).transpose(),
            _ => Err(bad("option")),
        }
    }
}

impl<T: Form> Form for Vec<T> {
    fn to_wire(&self) -> Value {
        Value::List(self.iter().map(T::to_wire).collect())
    }
    fn from_wire(v: Value) -> Result<Vec<T>> {
        list(v, "list")?.into_iter().map(T::from_wire).collect()
    }
}

/// An argument list: `[a, ..]`.
macro_rules! form_tuple {
    ($($t:ident $v:ident),+) => {
        impl<$($t: Form),+> Form for ($($t,)+) {
            fn to_wire(&self) -> Value {
                let ($($v,)+) = self;
                Value::List(vec![$($v.to_wire()),+])
            }
            fn from_wire(v: Value) -> Result<Self> {
                let [$($v),+] = fixed(v, "arguments")?;
                Ok(($($t::from_wire($v)?,)+))
            }
        }
    };
}
form_tuple!(A a);
form_tuple!(A a, B b);
form_tuple!(A a, B b, C c);
form_tuple!(A a, B b, C c, D d);
form_tuple!(A a, B b, C c, D d, E e);
form_tuple!(A a, B b, C c, D d, E e, F f);

/// A struct as the list of its fields, in the order given.
macro_rules! form_struct {
    ($t:ty, $what:literal, [$($f:ident),+ $(,)?]) => {
        impl Form for $t {
            fn to_wire(&self) -> Value {
                Value::List(vec![$(self.$f.to_wire()),+])
            }
            fn from_wire(v: Value) -> Result<$t> {
                let [$($f),+] = fixed(v, $what)?;
                Ok(Self { $($f: Form::from_wire($f)?),+ })
            }
        }
    };
}

/// An enum as `[number, field*]`, by the number given each case. A case listed as `refused` does
/// not travel: it is sent as `[]`, which no reader takes.
macro_rules! form_enum {
    ($t:ty, $what:literal, {$($n:literal => $case:ident $(($($f:ident),+))? $({$($g:ident),+})?),+ $(,)?} $(refused $no:pat)?) => {
        impl Form for $t {
            fn to_wire(&self) -> Value {
                Value::List(match self {
                    $(Self::$case $(($($f),+))? $({$($g),+})? => vec![Value::uint($n), $($($f.to_wire()),+)? $($($g.to_wire()),+)?],)+
                    $($no => Vec::new(),)?
                })
            }
            fn from_wire(v: Value) -> Result<$t> {
                let (case, a) = tagged(v, $what)?;
                match case {
                    $($n => {
                        let [$($($f),+)? $($($g),+)?] = args(a, $what)?;
                        Ok(Self::$case $(($(Form::from_wire($f)?),+))? $({$($g: Form::from_wire($g)?),+})?)
                    })+
                    _ => Err(bad($what)),
                }
            }
        }
    };
}

/// A fieldless enum as its place in a table of its cases.
macro_rules! form_place {
    ($t:ty, $what:literal, [$($case:expr),+ $(,)?]) => {
        impl Form for $t {
            fn to_wire(&self) -> Value {
                const CASES: &[$t] = &[$($case),+];
                Value::uint(CASES.iter().position(|k| k == self).unwrap_or(0) as u64)
            }
            fn from_wire(v: Value) -> Result<$t> {
                const CASES: &[$t] = &[$($case),+];
                CASES.get(usize::from_wire(v)?).copied().ok_or_else(|| bad($what))
            }
        }
    };
}
form_place!(DerivedFrom, "origin", [DerivedFrom::ValidityChanged, DerivedFrom::Expired, DerivedFrom::Purged, DerivedFrom::Arrived, DerivedFrom::LostAccess, DerivedFrom::Released]);
form_place!(CommitKind, "commit kind", [CommitKind::Content, CommitKind::Revert, CommitKind::Role, CommitKind::Snapshot]);
form_place!(ActorKind, "actor kind", [ActorKind::Thing, ActorKind::Node, ActorKind::Link, ActorKind::Key, ActorKind::Public, ActorKind::Unknown]);
form_place!(SyncState, "sync state", [SyncState::Synced, SyncState::Syncing, SyncState::NotConnected, SyncState::Stranded]);
form_place!(NotUndoableReason, "reason", [NotUndoableReason::NotKept, NotUndoableReason::Superseded]);

/// A type with a text form (`Display`, `FromStr`) as its text.
macro_rules! form_text {
    ($($t:ty),+) => {$(
        impl Form for $t {
            fn to_wire(&self) -> Value {
                Value::Str(self.to_string())
            }
            fn from_wire(v: Value) -> Result<$t> {
                String::from_wire(v)?.parse()
            }
        }
    )+};
}
form_text!(Link, ForkId);

/// A link's id: its thing.
impl Form for LinkId {
    fn to_wire(&self) -> Value {
        self.0.to_wire()
    }
    fn from_wire(v: Value) -> Result<LinkId> {
        Tid::from_wire(v).map(LinkId)
    }
}
form_place!(RefKind, "reference kind", [RefKind::Strong, RefKind::Weak]);
form_place!(Reads, "reads", [Reads::Kept, Reads::FromNow, Reads::All]);
form_place!(ForkSide, "side", [ForkSide::Author, ForkSide::Removed]);

form_struct!(GrantOpts, "grant options", [until, retain_copy, may_grant, reads, leave_adminless]);
form_struct!(SetRoleOpts, "role options", [retain_copy, leave_adminless]);
form_struct!(LinkInfo, "link info", [id, target, role, until, single_use]);
form_struct!(Fork, "fork", [id, target, author, removed, commit, side, chosen]);
form_struct!(Client, "client", [thing, until]);
form_struct!(Backlink, "backlink", [ak, tid, kind]);
form_struct!(BacklinkQuery, "query", [aspect, after, limit]);
form_struct!(BacklinkPage, "page", [backlinks, more]);
form_struct!(ActorRole, "actor", [actor, kind, role, until, through]);
form_struct!(CommitQuery, "query", [from, limit, authors, kinds, reverts, reverted_by, in_effect]);
form_struct!(CommitPage, "page", [commits, more]);
form_struct!(PathOp, "path op", [path, op]);

form_enum!(Step, "path step", { 0 => Field(id), 1 => Case(id), 2 => Key(k), 3 => Index(i), 4 => Elem(e) });
form_enum!(PathSeg, "path step", { 0 => Field(id), 1 => Case(id), 2 => Key(k), 3 => Index(i) });
// the ops naming sequence elements by their place in the CRDT are no API call's
form_enum!(Op, "op", {
    0 => Set(v),
    1 => Replace(v),
    2 => Put(v),
    3 => RemoveAspect,
    4 => Add(v),
    5 => Remove(v),
    6 => Inc(v),
    7 => Insert { at, items },
    8 => Delete { at, len },
    9 => Move { at, len, to },
    10 => Edit { base, new },
} refused Op::InsertAfter { .. } | Op::DeleteDots { .. } | Op::Paste { .. });
form_enum!(WriteOp, "write op", {
    0 => Create(rec),
    1 => CreateActor(rec),
    2 => Path { tid, key, op },
    3 => Fire { tid, key, v, replaces },
    4 => PurgeBy { tid, key, by },
    5 => Purge { tid, key },
    6 => PurgeCommit { tid, key, commit },
    7 => PurgeThing(tid),
    8 => Expires { tid, key, at },
    9 => PurgeOnReplace { tid, key, on },
});
form_enum!(Origin, "origin", { 0 => Initial, 1 => Local(s), 2 => Remote(s), 3 => Derived(d) });
form_enum!(Body<Value>, "body", { 0 => Held(v), 1 => TooLarge { limit }, 2 => Purged { by, author }, 3 => NotFetched });
form_enum!(Scope, "scope", { 0 => Thing(t), 1 => Aspects(v) });
form_enum!(Address, "address", { 0 => Writes(s), 1 => Fired(t, ak), 2 => Versions(t, ak, c) });
form_enum!(CommitFrom, "from", { 0 => Newest, 1 => Oldest, 2 => Before(p), 3 => After(p) });
form_enum!(SyncScope, "sync scope", { 0 => All, 1 => Thing(t) });
form_enum!(Expiry, "expiry", { 0 => At(t), 1 => In(d) });

impl Form for Path {
    fn to_wire(&self) -> Value {
        self.0.to_wire()
    }
    fn from_wire(v: Value) -> Result<Path> {
        Vec::from_wire(v).map(Path)
    }
}

/// A client's secret: its 32 bytes.
impl Form for ClientSecret {
    fn to_wire(&self) -> Value {
        Value::bytes(self.expose())
    }
    fn from_wire(v: Value) -> Result<ClientSecret> {
        v.as_array().map(ClientSecret::from_bytes).ok_or_else(|| bad("secret"))
    }
}

/// An outcome carried as a value (a read's, a wait's Notify).
fn outcome_value(v: Value) -> Result<Outcome> {
    Outcome::from_value(v).map_err(|_| bad("outcome"))
}

/// An outcome carried as a value (a wait's Notify) as a call's result.
pub(crate) fn outcome_from(v: Value) -> Result<Value> {
    result_of(outcome_value(v)?)
}

/// A call's result as an outcome.
pub(crate) fn outcome(r: Result<Value>) -> Outcome {
    match r {
        Ok(value) => Outcome::Ok { value },
        Err(e) => outcome_of(&e),
    }
}

/// A read's result: `[0, Opt(value)]` or an error's outcome.
impl Form for Result<Option<Value>> {
    fn to_wire(&self) -> Value {
        match self {
            Ok(v) => Outcome::Ok { value: v.to_wire() },
            Err(e) => outcome_of(e),
        }
        .to_value()
    }
    fn from_wire(v: Value) -> Result<Result<Option<Value>>> {
        match result_of(outcome_value(v)?) {
            Ok(v) => Form::from_wire(v).map(Ok),
            Err(e) => Ok(Err(e)),
        }
    }
}

/// A commit's position: `[ts, commit id]`.
impl Form for CommitPos {
    fn to_wire(&self) -> Value {
        (self.0.ts, self.0.id).to_wire()
    }
    fn from_wire(v: Value) -> Result<CommitPos> {
        let (ts, id) = Form::from_wire(v)?;
        Ok(CommitPos::of(ts, id))
    }
}

/// A commit: `[stamp, kind, Opt(reverts), [reverted_by*], in_effect, [part*]]`, a part
/// `[tid, ak, valid, body, Opt(edited)]`.
impl Form for Commit {
    fn to_wire(&self) -> Value {
        let parts = self.parts().map(|(t, ak, p)| Value::List(vec![t.to_wire(), ak.to_wire(), p.valid.to_wire(), p.body.to_wire(), p.edited.to_wire()])).collect();
        Value::List(vec![self.stamp.to_wire(), self.kind.to_wire(), self.reverts.to_wire(), self.reverted_by.to_wire(), self.in_effect.to_wire(), Value::List(parts)])
    }
    fn from_wire(v: Value) -> Result<Commit> {
        let (stamp, kind, reverts, reverted_by, in_effect, parts): (_, _, _, _, _, Vec<_>) = Form::from_wire(v)?;
        let parts = parts.into_iter().map(|(t, ak, valid, body, edited)| (t, ak, Part { valid, body, edited })).collect();
        Ok(Commit::of(stamp, kind, reverts, reverted_by, in_effect, parts))
    }
}

/// `grants`: `[[actor, role, Opt(until), retain_copy, may_grant, from_now]*]`.
impl Form for Grants {
    fn to_wire(&self) -> Value {
        self.iter().map(|(h, g)| (*h, g.role, g.until, g.retain_copy, g.may_grant, g.from_now)).collect::<Vec<_>>().to_wire()
    }
    fn from_wire(v: Value) -> Result<Grants> {
        Ok(Vec::from_wire(v)?.into_iter().map(|(h, role, until, retain_copy, may_grant, from_now)| (h, Grant { role, until, retain_copy, may_grant, from_now })).collect())
    }
}

/// An origin's, a commit's, and `created`, `changed` (in an `Opt`): `[commit id, author, ts, received]`.
impl Form for Stamp {
    fn to_wire(&self) -> Value {
        (self.id, self.author, self.ts, self.received).to_wire()
    }
    fn from_wire(v: Value) -> Result<Stamp> {
        let (id, author, ts, received) = Form::from_wire(v)?;
        Ok(Stamp::new(id, author, ts, received))
    }
}

/// `status`: `[connected, [[tid, state, not_taking, [tid*]]*]]`, state 0 synced, 1
/// syncing, 2 not connected, 3 stranded, by whom.
impl Form for Status {
    fn to_wire(&self) -> Value {
        let things: Vec<_> = self.things.iter().map(|(t, g)| (*t, g.state, g.not_taking, g.stranded_by.iter().copied().collect::<Vec<_>>())).collect();
        (self.connected, things).to_wire()
    }
    fn from_wire(v: Value) -> Result<Status> {
        let (connected, things): (_, Vec<(_, _, _, Vec<_>)>) = Form::from_wire(v)?;
        Ok(Status { connected, things: things.into_iter().map(|(t, state, not_taking, by)| (t, ThingSync { state, not_taking, stranded_by: by.into_iter().collect() })).collect() })
    }
}

/// A commit listener's event: `[0, commit id, Opt(commit)]`, `[1]` read again, `[2, code,
/// detail*]` ended.
impl Form for CommitEvent {
    fn to_wire(&self) -> Value {
        match self {
            CommitEvent::Commit { id, commit } => Value::List(vec![Value::uint(0), id.to_wire(), commit.to_wire()]),
            CommitEvent::Reread => Value::List(vec![Value::uint(1)]),
            CommitEvent::Ended(e) => {
                let Outcome::Err { code, detail } = outcome_of(e) else { return Value::List(vec![Value::uint(1)]) };
                let mut v = vec![Value::uint(2), Value::uint(code)];
                v.extend(detail);
                Value::List(v)
            }
        }
    }
    fn from_wire(v: Value) -> Result<CommitEvent> {
        let (case, a) = tagged(v, "commit event")?;
        let w = "commit event";
        match case {
            0 => {
                let [id, commit] = args(a, w)?;
                Ok(CommitEvent::Commit { id: Form::from_wire(id)?, commit: Form::from_wire(commit)? })
            }
            1 => args(a, w).map(|[]| CommitEvent::Reread),
            2 => {
                let (code, detail) = a.split_first().ok_or_else(|| bad(w))?;
                Ok(CommitEvent::Ended(error_of(uint(code, w)?, detail.to_vec())))
            }
            _ => Err(bad(w)),
        }
    }
}

/// The API errors by their codes, each with its details in order.
macro_rules! error_codes {
    ($($code:ident => $case:ident $(($($f:ident),+))? $({$($g:ident),+})?),+ $(,)?) => {
        /// An API error as a Reply's outcome (spec/wire.md §11.2 Outcome error codes).
        pub(crate) fn outcome_of(e: &Error) -> Outcome {
            let (code, detail) = match e {
                $(Error::$case $(($($f),+))? $({$($g),+})? => (ApiCode::$code, vec![$($($f.to_wire()),+)? $($($g.to_wire()),+)?]),)+
            };
            Outcome::Err { code, detail }
        }

        fn coded(code: u64, detail: Vec<Value>) -> Result<Error> {
            match code {
                $(ApiCode::$code => {
                    let [$($($f),+)? $($($g),+)?] = args(detail, "error")?;
                    Ok(Error::$case $(($(Form::from_wire($f)?),+))? $({$($g: Form::from_wire($g)?),+})?)
                })+
                _ => Err(bad("error code")),
            }
        }
    };
}
error_codes! {
    UNKNOWN_THING => UnknownThing { tid },
    PERMISSION => Permission { tid, needs },
    TYPE => Type { path, reason },
    TOO_LARGE => TooLarge { limit },
    NOT_UNDOABLE => NotUndoable { commit, reason },
    STRANDED => Stranded { things },
    INVALID => Invalid(m),
    STORAGE => Storage(m),
    NETWORK => Network(m),
    UNSUPPORTED => Unsupported(m),
    OUTCOME_UNKNOWN => OutcomeUnknown,
    REFUSED => Refused(m),
    CLOSED => Closed,
    IN_USE => InUse,
    LEAVES_NO_ADMIN => LeavesNoAdmin { tid },
    NOT_ACTOR => NotActor { tid },
    PENDING => Pending { tid },
}

/// The API error a Reply's error outcome stands for; an unknown code, or a detail that does not
/// read as its code's, is told as the text in it.
pub(crate) fn error_of(code: u64, detail: Vec<Value>) -> Error {
    let text = detail.iter().find_map(|v| if let Value::Str(s) = v { Some(s.clone()) } else { None }).unwrap_or_default();
    coded(code, detail).unwrap_or(Error::Invalid(text))
}

/// A Reply's outcome as a call's result.
pub(crate) fn result_of(o: Outcome) -> Result<Value> {
    match o {
        Outcome::Ok { value } => Ok(value),
        Outcome::Err { code, detail } => Err(error_of(code, detail)),
    }
}
