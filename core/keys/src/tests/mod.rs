#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The rules against small worlds walked whole (`walks`), each judgement and refusal alone (`tables`), and real
//! keys handed from writer to reader (`chains`).

mod chains;
mod tables;
mod walks;

use crate::{ActorView, Actors, Counts, Found, Said, Succeeded};
use osis_base::{ActorKey, ActorKeyId, CommitId, KEM_KEY_LEN, KeyId, LevelKeys, SIGN_KEY_LEN, Tid, Weak};
use osis_schema::core_types::{Gives, Keys, SealId, Secrets};
use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

pub fn tid(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}
pub fn key(n: u8) -> KeyId {
    KeyId([n; 32])
}
pub fn commit(n: u8) -> CommitId {
    CommitId([n; 32])
}
pub fn ids(ks: &[u8]) -> BTreeSet<KeyId> {
    ks.iter().map(|k| key(*k)).collect()
}

/// Keys by name alone, with their IDs.
fn made_up(n: u8) -> &'static (ActorKeyId, ActorKey) {
    static ALL: OnceLock<Vec<(ActorKeyId, ActorKey)>> = OnceLock::new();
    let one = |n: u8| ActorKey::new([n; SIGN_KEY_LEN], [2; KEM_KEY_LEN]);
    &ALL.get_or_init(|| (0..=255).map(one).map(|k| (k.id(), k)).collect())[usize::from(n)]
}
pub fn public(n: u8) -> ActorKey {
    made_up(n).1.clone()
}
pub fn aid(n: u8) -> ActorKeyId {
    made_up(n).0
}
pub fn aids(ks: &[u8]) -> BTreeSet<ActorKeyId> {
    ks.iter().map(|k| aid(*k)).collect()
}
/// A whole succession `n` replacing the sets of admin keys `by` with one key for every level, `n`.
pub fn whole(n: u8, by: &[u8]) -> Succeeded {
    Succeeded { id: commit(n), by: by.iter().map(|k| aid(*k)).collect(), gives: Gives::Whole(LevelKeys::one(public(n))) }
}
/// An actor of first key `first`, of these successions, all but `not` gone by.
pub fn view(first: u8, successions: &[Succeeded], not: &[u8]) -> Arc<ActorView> {
    Arc::new(ActorView::of(&LevelKeys::one(public(first)), successions, |c| !not.contains(&c.0[0])))
}
/// Actors `ns`, each by the one key of its number.
pub fn plain_actors(ns: &[u8]) -> Actors {
    ns.iter().map(|n| (tid(*n), view(*n, &[], &[]))).collect()
}
/// The seal of key `k` to `a`.
pub fn at(key: KeyId, actor: Tid) -> SealId {
    SealId { key, actor: Weak(actor) }
}
/// What commit `c` says by its parts.
pub fn said(c: CommitId, supersedes: &[KeyId], keys: &Keys, secrets: Option<&Secrets>, untrue: Found) -> Said {
    Said::of(Counts::Yes, c, supersedes, keys, &secrets.into_iter().flat_map(|s| s.seals.keys()).copied().collect(), untrue)
}
