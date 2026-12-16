#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The rules against the models' cases (`walks`), each judgement and refusal alone (`tables`), and real
//! keys handed from writer to reader (`chains`).

mod chains;
mod tables;
mod walks;

use crate::{Said, ThingKeys, World};
use osis_base::{Actor, CommitId, KeyActorId, KeyId, Tid};
use osis_schema::core_types::{Keys, Secrets};
use std::sync::Arc;

pub fn tid(n: u8) -> Tid {
    Tid::from_bytes([n; 15])
}
pub fn thing(n: u8) -> Actor {
    Actor::Thing(tid(n))
}
/// A key actor by name alone.
pub fn person(n: u8) -> Actor {
    Actor::Key(KeyActorId([n; 32]))
}
pub fn key(n: u8) -> KeyId {
    KeyId([n; 32])
}
pub fn commit(n: u8) -> CommitId {
    CommitId([n; 32])
}

/// `x`'s keys in `w`, to change.
pub fn of(w: &mut World, x: u8) -> &mut ThingKeys {
    Arc::make_mut(w.entry(tid(x)).or_default())
}
/// Takes a commit's parts into `t`, all that they name counting.
pub fn take(t: &mut ThingKeys, c: CommitId, supersedes: &[KeyId], keys: &Keys, secrets: Option<&Secrets>) {
    t.add(&Said::of(c, supersedes, keys, secrets.into_iter().flat_map(|s| s.boxes.keys())), |_| true, |_, _| true);
}
