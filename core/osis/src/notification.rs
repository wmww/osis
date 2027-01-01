//! `core::Notification`, in the API's own names (notes/notifications.md).

use crate::CommitId;
use osis_base::{ActorId, Time, Value, Weak};
use osis_schema::core_types::{self as ct, NotificationKind};
use osis_schema::{Codec, PathError};

/// What a node tells its user once, and how often it happened (`core::NOTIFICATION`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    /// What happened. `None`: something this build does not know, which the rest still tells.
    pub kind: Option<NotificationKind>,
    /// For a person.
    pub message: String,
    /// For a developer.
    pub details: String,
    /// How many times it happened.
    pub count: u64,
    /// The first time.
    pub first: Time,
    /// The last time so far.
    pub last: Time,
    /// The things it is about, in the order its kind says.
    pub things: Vec<Weak>,
    /// Who it is about, in the order its kind says.
    pub actors: Vec<ActorId>,
    /// The commit it is about.
    pub commit: Option<CommitId>,
}

#[doc(hidden)]
impl Codec for Notification {
    const CHECKS_ITSELF: bool = true;
    fn to_value(&self) -> Value {
        let Notification { kind, message, details, count, first, last, things, actors, commit } = self.clone();
        ct::Notification { kind, message, details, count, first, last, things, actors, commit: commit.map(|c| c.0) }.to_value()
    }
    fn from_value(v: &Value) -> Result<Notification, PathError> {
        let ct::Notification { kind, message, details, count, first, last, things, actors, commit } = ct::Notification::from_value(v)?;
        Ok(Notification { kind, message, details, count, first, last, things, actors, commit: commit.map(CommitId) })
    }
}
