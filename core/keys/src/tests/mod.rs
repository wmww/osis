#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! The rules against small worlds walked whole (`walks`), each judgement and refusal alone (`tables`), and real
//! keys handed from writer to reader (`chains`).

mod chains;
mod tables;
mod walks;

use crate::{ActorView, Actors, Counts, Found, SetStands, Said, Stands};
use osis_base::{ActorId, ActingKey, ActingKeyId, CommitId, Gives, KEM_KEY_LEN, KeyId, ActingKeySet, SIGN_KEY_LEN, SuccessionId, Tid, Ts};
use osis_schema::core_types::{Keys, SealId, Secrets};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

pub fn tid(n: u8) -> Tid {
    Tid::from_bytes([n; 24])
}
pub fn act(n: u8) -> ActorId {
    ActorId::from_bytes([n; 32])
}
pub fn succ(n: u8) -> SuccessionId {
    SuccessionId([n; 32])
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
fn made_up(n: u8) -> &'static (ActingKeyId, ActingKey) {
    static ALL: OnceLock<Vec<(ActingKeyId, ActingKey)>> = OnceLock::new();
    let one = |n: u8| ActingKey::new([n; SIGN_KEY_LEN], [2; KEM_KEY_LEN]);
    &ALL.get_or_init(|| (0..=255).map(one).map(|k| (k.id(), k)).collect())[usize::from(n)]
}
pub fn public(n: u8) -> ActingKey {
    made_up(n).1.clone()
}
pub fn aid(n: u8) -> ActingKeyId {
    made_up(n).0
}
pub fn aids(ks: &[u8]) -> BTreeSet<ActingKeyId> {
    ks.iter().map(|k| aid(*k)).collect()
}
/// An admin succession `n` replacing the sets of admin keys `by` with one key for every level, `n`.
pub fn by_admin(n: u8, by: &[u8]) -> Succeeded {
    Succeeded { id: succ(n), by: by.iter().map(|k| aid(*k)).collect(), gives: Gives::Admin(ActingKeySet::one(public(n))) }
}
/// A succession, signed with keys `by`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succeeded {
    pub id: SuccessionId,
    pub by: Vec<ActingKeyId>,
    pub gives: Gives,
}
/// An actor of first keys `first` as osis-perm has it, `goes_by` telling which rivals the node goes by.
pub fn actor_view(first: &ActingKeySet, successions: &[Succeeded], goes_by: impl Fn(&SuccessionId) -> bool) -> ActorView {
    let f = act(0xfe);
    let mut public: BTreeMap<ActingKeyId, ActingKey> = first.keys().map(|(_, k)| (k.id(), k.clone())).collect();
    let mut all = vec![];
    for (n, s) in successions.iter().enumerate() {
        let (gives, keys) = match &s.gives {
            Gives::Admin(k) => (osis_perm::Gives::Keys(osis_perm::Keys::of(k)), k.keys().map(|x| x.1.clone()).collect()),
            Gives::Write { write, read } => (osis_perm::Gives::Keys(osis_perm::Keys { admin: None, write: write.id(), read: read.as_ref().unwrap_or(write).id() }), std::iter::once(write.clone()).chain(read.clone()).collect()),
            Gives::Nothing => (osis_perm::Gives::Nothing, vec![]),
            Gives::To(s) => (osis_perm::Gives::To(*s), vec![]),
        };
        public.extend(keys.into_iter().map(|k| (k.id(), k)));
        all.push(osis_perm::Succession { id: s.id, actor: f, ts: Ts::ZERO, received: n as u64, signed: s.by.clone(), gives, names: vec![], puts_out: vec![], inner_author: None });
    }
    // (each replaces the sets that have a key it is signed with)
    let sets: Vec<(SuccessionId, osis_perm::Keys)> = std::iter::once((SuccessionId::first(&f), osis_perm::Keys::of(first))).chain(all.iter().filter_map(|s| if let osis_perm::Gives::Keys(k) = s.gives { Some((s.id, k)) } else { None })).collect();
    for s in &mut all {
        let write = matches!(s.gives, osis_perm::Gives::Keys(k) if k.admin.is_none());
        s.names = sets.iter().filter(|(id, k)| *id != s.id && if write { Some(k.write) } else { k.admin }.is_some_and(|k| s.signed.contains(&k))).map(|x| x.0).collect();
    }
    let mut actors = osis_perm::Actors::default();
    actors.set_out(successions.iter().map(|s| s.id).filter(|c| !goes_by(c)).collect(), &|_| false);
    actors.sync(&[(f, Some(osis_perm::Keys::of(first)))], &[], &all, &|_| false);
    let stand = |s| match s {
        osis_perm::Stand::Current => Stands::Current,
        osis_perm::Stand::Replaced => Stands::Replaced,
        osis_perm::Stand::Astray => Stands::Astray,
    };
    let sets: Vec<SetStands> = actors.stands(&f).into_iter().map(|(_, k, s)| SetStands { keys: [k.admin, Some(k.write), Some(k.read)], stands: s.map(stand) }).collect();
    // (one signed with a key of none of them is not known to be its)
    let known: BTreeSet<ActingKeyId> = sets.iter().flat_map(|s| s.keys).flatten().collect();
    public.retain(|k, _| known.contains(k));
    ActorView::of(public, &sets)
}
/// An actor of first key `first`, of these successions, all but `not` gone by.
pub fn view(first: u8, successions: &[Succeeded], not: &[u8]) -> Arc<ActorView> {
    Arc::new(actor_view(&ActingKeySet::one(public(first)), successions, |c| !not.contains(&c.0[0])))
}
/// Actors `ns`, each by the one key of its number.
pub fn plain_actors(ns: &[u8]) -> Actors {
    ns.iter().map(|n| (act(*n), view(*n, &[], &[]))).collect()
}
/// The seal of key `k` to `a`.
pub fn at(key: KeyId, actor: ActorId) -> SealId {
    SealId { key, actor }
}
/// What commit `c` says by its parts.
pub fn said(c: CommitId, supersedes: &[KeyId], keys: &Keys, _: Option<&Secrets>, untrue: Found) -> Said {
    Said::of(Counts::Yes, c, supersedes, keys, untrue)
}
