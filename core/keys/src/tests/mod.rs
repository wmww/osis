#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The rules against the models' cases (`walks`), each judgement and refusal alone (`tables`), and real
//! keys handed from writer to reader (`chains`).

mod chains;
mod tables;
mod walks;

use crate::{BoxSecret, Found, Names, Said, ThingKeys, World};
use osis_base::{Actor, CommitId, KeyActorId, KeyId, Tid};
use osis_schema::Codec;
use osis_schema::core_types::{BoxKey, Keys, Secrets};
use std::collections::BTreeSet;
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
/// The secret of `a`'s grant on every thing here.
pub fn secret_of(a: &Actor) -> [u8; 32] {
    osis_base::hash::hash(&osis_base::encode(&a.to_value()))
}
/// The box of key `k` to `a`.
pub fn at(k: KeyId, a: Actor) -> BoxKey {
    BoxSecret::of(&secret_of(&a)).name(&k, &a)
}
/// The keys `to` as the box of `k` to `a` gives them.
pub fn to(k: KeyId, a: Actor, to: &BTreeSet<KeyId>) -> BTreeSet<KeyId> {
    to.iter().map(|j| BoxSecret::of(&secret_of(&a)).key(&k, j)).collect()
}
/// Every key by a short name.
fn short() -> BTreeSet<KeyId> {
    (0..=255).map(key).collect()
}
/// Whom the boxes of a part are for, `known` the keys known of every actor.
pub fn names(keys: &Keys, boxes: &BTreeSet<BoxKey>, known: BTreeSet<KeyId>) -> Names {
    static ALL: std::sync::OnceLock<Vec<(Actor, [u8; 32])>> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(|| {
        let real = (0..12).map(|n| Actor::Key(osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([n; 32])).id()));
        (0..60).flat_map(|n| [thing(n), person(n)]).chain(real).chain([Actor::PUBLIC]).map(|a| (a, secret_of(&a))).collect()
    });
    let known = Arc::new(known);
    Names::read(keys, boxes, all.iter().copied(), |_| known.clone())
}
/// What commit `c` says by its parts, `known` the keys known of every actor.
pub fn said(c: CommitId, supersedes: &[KeyId], keys: &Keys, secrets: Option<&Secrets>, known: BTreeSet<KeyId>, untrue: Found) -> Said {
    let boxes = secrets.into_iter().flat_map(|s| s.boxes.keys()).copied().collect();
    Said::of(c, supersedes, keys, &boxes, &names(keys, &boxes, known), untrue)
}
/// Takes a commit's parts into `t`, all that they name counting.
pub fn take(t: &mut ThingKeys, c: CommitId, supersedes: &[KeyId], keys: &Keys, secrets: Option<&Secrets>) {
    t.add(&said(c, supersedes, keys, secrets, short(), Found::default()), true, |_, _| true);
}
