//! Published KEM keys (spec/crypto.md §3): which keysets carry a KEM key when written (`bare`).
//!
//! Invariant: a keyset carries a KEM key iff its thing is an actor with its write: making an
//! actor rotates all four roles with KEM keys, and every rotation of an actor writes them.
//! Nothing seals to a keyset without one (`members::sealing_at`: no candidate, so a newer
//! KEM-less keyset leaves the holder out rather than sealing at an older one, which a party
//! removed since may hold). Who writes each input: the actor mark its admins' (judged by the
//! timelines); the creation record its minting's.

use crate::engine::Tx;
use osis_base::{Role, Tid};
use std::collections::BTreeSet;

/// The roles of `roles` a rotation of `a` now writes without a KEM key: all of them unless `a`
/// is an actor (minted with a key, or marked) by what this node holds or what the transaction
/// makes (`Tx::publishing`).
pub(crate) fn bare(tx: &Tx<'_>, a: &Tid, roles: &BTreeSet<Role>) -> BTreeSet<Role> {
    if tx.core.is_actor(a) || tx.publishing.contains(a) { BTreeSet::new() } else { roles.clone() }
}
