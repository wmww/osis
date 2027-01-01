//! Keys of a schema read at run time (`Schema`), and the core keys apps use. `Aspect<T>` and `Signal<T>` constants come from
//! codegen (osis-schema).

use crate::error::{Error, Result};
use osis_base::{Ak, Value};
use osis_schema::{Aspect, RawKey, SchemaRef, Signal};
use std::sync::Arc;

/// A `.osis` schema read at run time, for what handles aspects it was not compiled for: a form, a command line.
#[derive(Clone, Debug)]
pub struct Schema(Arc<osis_schema::Schema>);

impl Schema {
    /// The schema `source` says; `Invalid` names the place in it by `name`, as `name:line:column`. One that declares an aspect
    /// of osis itself (`core`) is `Invalid`.
    pub fn parse(name: &str, source: &str) -> Result<Schema> {
        let s = osis_schema::parse(name, source).map_err(|e| Error::Invalid(e.to_string()))?;
        if s.declares_core() {
            return Err(Error::Invalid(format!("{name}: an app's schema declares no aspect of osis itself")));
        }
        Ok(Schema(Arc::new(s)))
    }

    /// The key of `ak`, where this schema declares it, or osis itself does (`core`).
    pub fn key(&self, ak: &Ak) -> Option<AnyKey> {
        let core = osis_schema::core_schema().aspects.contains_key(ak.as_str());
        if !core && !self.0.aspects.contains_key(ak.as_str()) {
            return None;
        }
        Some(AnyKey::of(ak, Some(if core { SchemaRef::Static(&osis_schema::CORE) } else { SchemaRef::Shared(self.0.clone()) })))
    }
}

/// A key known at run time alone, its values plain `Value`s.
#[derive(Clone, Debug)]
pub enum AnyKey {
    /// Of an aspect with a value.
    Aspect(Aspect<Value>),
    /// Of a signal.
    Signal(Signal<Value>),
}

impl AnyKey {
    /// The key of `ak` by no schema: what is there is read as it is stored, and what is written is checked by nothing.
    pub fn untyped(ak: &Ak) -> AnyKey {
        AnyKey::of(ak, None)
    }

    fn of(ak: &Ak, schema: Option<SchemaRef>) -> AnyKey {
        if ak.signal() { AnyKey::Signal(Signal::read(ak.clone(), schema)) } else { AnyKey::Aspect(Aspect::read(ak.clone(), schema)) }
    }

    /// The type of its values; `None` where it is `untyped`.
    pub fn value_type(&self) -> Option<crate::Type> {
        let (schema, ak) = match self {
            AnyKey::Aspect(k) => (k.shared_schema(), k.name()),
            AnyKey::Signal(k) => (k.shared_schema(), k.name()),
        };
        let s = schema?;
        let ty = s.aspects.get(ak.as_str())?.ty.clone();
        Some(crate::value_type::nested(s, ty))
    }
}

/// Aspects every app shares the meaning of, and what a thing keeps of replaced content.
pub mod core {
    /// What a thing is called.
    pub use osis_schema::core_types::NAME;
    /// A thing's main text.
    pub use osis_schema::core_types::BODY;
    /// Marks a thing as a tag.
    pub use osis_schema::core_types::TAG;
    pub use osis_schema::core_types::Tag;
    /// What a thing references: strongs (what belongs with it: a tag's members, what a node
    /// keeps) and weaks.
    pub use osis_schema::core_types::HOLDS;
    pub use crate::retention::{History, RetentionEntry, RetentionSetting};
    /// What a thing keeps of replaced content, by aspect, and the expiry its writes get. An admin
    /// sets it, at any time.
    pub const RETENTION: osis_schema::Aspect<RetentionSetting> = osis_schema::Aspect::new(osis_commit::retention::RETENTION, &osis_schema::CORE);
    /// Who has which role on a thing. Absent where this handle may not read the thing, and changed by `Osis::set_role`
    /// alone. Who is behind an actor is seen on its thing, by those with a role there.
    pub const GRANTS: osis_schema::Aspect<std::collections::BTreeMap<osis_base::ActorId, crate::Grant>> = osis_schema::core_types::roles();
    /// On a node root: the thing that says for whom this node acts, such as an account, and holds what its admins set for it.
    /// For a library that makes one.
    pub use osis_schema::core_types::SETTINGS;
    /// On a node root: the things whose readers are to find this node. It writes on each where it listens, now and as that
    /// changes. Taken out, what it wrote there stays.
    pub use osis_schema::core_types::DIAL_ON;
    /// On a node root: the programs that may use this node from elsewhere (`Osis::connect`), by the actor each is. That is
    /// the actor of a thing made for it, and the program may do what that actor is granted.
    ///
    /// To take one away destroy its `thing` (`Osis::destroy`): at once its sessions end, and its actor's roles count
    /// nowhere. Its entry then says nothing, and may go whenever. Without its entry a program is shut out at once too, but
    /// its actor goes on showing among the grants it was given.
    pub use osis_schema::core_types::{CLIENTS, Client};
    /// On a node root (`node_root()`): what the node tells its user, fired by the node alone and
    /// read by it alone: errors and warnings about its data, its peers and its store, each a
    /// `Notification` naming what it is about. Listen with `on_fire(db.node_root(), NOTIFICATION, ..)`,
    /// list with `Reads::history`; a report's later occurrences raise its `count`, each a replacement of the same
    /// fire. Kept as the node root's `RETENTION` says (written at first start; a
    /// setting keeping none turns them off). A kind this build does not know reads as `kind:
    /// None`, its `message` and `details` still there.
    pub const NOTIFICATION: osis_schema::Signal<Notification> = osis_schema::Signal::new("notification~0", &osis_schema::CORE);
    pub use osis_schema::core_types::NotificationKind;
    pub use crate::notification::Notification;
}

/// Which calls each key kind takes, checked at compile time: value operations do not compile on
/// a `Signal`, signal operations not on an `Aspect`. The first test is the same setup taking every allowed call, so each failing
/// one fails for its one forbidden call.
/// ```
/// # use osis::{Scope, Start, p, internals::checks::{N, PING}};
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let mut w = db.write();
/// # let keep = osis::core::RetentionEntry { history: Some(osis::core::History::Forever), ..Default::default() };
/// # w.at(t, osis::core::RETENTION).set(&osis::core::RetentionSetting { rules: [(osis::Ak::new("t:ping~0").unwrap(), keep)].into(), ..Default::default() }).unwrap();
/// // what each kind takes
/// w.at(t, N).set(&1).unwrap();
/// w.at(t, N).edit(&1, &2).unwrap();
/// w.at(t, N).set(&1i64).unwrap();
/// w.at(t, N).remove().unwrap();
/// w.commit().unwrap();
/// let mut w = db.write();
/// w.at(t, PING).fire(&1).unwrap();
/// let fire = w.commit().unwrap().unwrap();
/// let mut w = db.write();
/// w.at(t, PING).replace(fire, &2).unwrap();
/// w.commit().unwrap();
/// let _ = db.at(t, N).get().unwrap();
/// let _ = db.at(t, N).path::<i64>(p![]).get().unwrap();
/// assert_eq!(db.history(&Scope::Aspects(vec![(t, PING.name())]), Start::Newest, 9).unwrap().items.len(), 1);
/// assert_eq!(db.history(&Scope::Commit(fire), Start::Newest, 9).unwrap().items.len(), 2);
/// let _ = db.on_fire(t, PING, |_| {});
/// ```
///
/// `get` on a signal:
/// ```compile_fail,E0308
/// # use osis::{Scope, Start, p, internals::checks::{N, PING}};
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let mut w = db.write();
/// let _ = db.at(t, PING).get();
/// ```
///
/// `set` on a signal:
/// ```compile_fail,E0599
/// # use osis::{Scope, Start, p, internals::checks::{N, PING}};
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let mut w = db.write();
/// let _ = w.at(t, PING).set(&1);
/// ```
///
/// `fire` on a value key:
/// ```compile_fail,E0599
/// # use osis::{Scope, Start, p, internals::checks::{N, PING}};
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let mut w = db.write();
/// let _ = w.at(t, N).fire(&1);
/// ```
///
/// `on_fire` on a value key:
/// ```compile_fail,E0308
/// # use osis::{Scope, Start, p, internals::checks::{N, PING}};
/// # let (db, t) = osis::internals::checks::node().unwrap();
/// # let mut w = db.write();
/// let _ = db.on_fire(t, N, |_| {});
/// ```
#[cfg(doctest)]
pub struct KeyKinds;
