//! Which epoch to wrap under (spec/crypto.md §5) and which epochs role key come from
//! (spec/sync-store.md §2, spec/sync-store.md §6). osis-blob derives and uses the keys.

use crate::epoch::{ThingEpochs, RoleEpochs};
use osis_base::Role;
use osis_crypto::{Epoch, RoleKey, Secret32, SigningSecret, VerifyingKey, role_key};

/// The wrap epoch for a fresh encryption: the newest current (established) read epoch whose secret is
/// held. None: the node is stranded and places nothing (spec/crypto.md §5).
pub fn wrap_epoch(read: &RoleEpochs) -> Option<Epoch> {
    read.newest_held().map(|(e, _)| e)
}

/// The epochs a registration uses: the newest (established) of each role in `Role::ALL` order,
/// with its secret (spec/permissions.md §3 Rotation duties): the sync, write and admin epochs derive the step's
/// role keys (its step key is the sync epoch's claim key, spec/sync-store.md §3). None when a role's
/// newest is not held (only an admin, holding every role, registers).
pub fn registration_epochs(a: &ThingEpochs) -> Option<[(Epoch, &Secret32); 4]> {
    let get = |r: Role| -> Option<(Epoch, &Secret32)> {
        let re = a.role(r);
        let e = re.newest()?;
        re.secret(&e).map(|s| (e, s.secret()))
    };
    Some([get(Role::Sync)?, get(Role::Read)?, get(Role::Write)?, get(Role::Admin)?])
}

/// The held epoch of `a` whose role key `l` is `key` (a peer's head's
/// registered key): the node talks to that peer with it (spec/sync-store.md §3). Any held secret,
/// established or not: opening a unit is not encrypting under (spec/crypto.md §4 Blocked). A stamp,
/// or delete under it needs `RoleEpochs::is_established`.
pub fn registered_epoch(a: &ThingEpochs, l: RoleKey, key: &VerifyingKey) -> Option<Epoch> {
    registered_key(a, l, key).map(|(e, _)| e)
}

/// `registered_epoch` with the role key it derives (reading-only secrets included): found by
/// deriving each held secret's, so the one found is not derived again.
pub fn registered_key(a: &ThingEpochs, l: RoleKey, key: &VerifyingKey) -> Option<(Epoch, SigningSecret)> {
    a.role(l.role()).held_newest_first().into_iter().map(|(e, s)| (e, role_key(l, s))).find(|(_, k)| k.verifying_key() == *key)
}

/// Whether a head bears, for some role key, a key of no epoch current at a node holding `a`
/// (notes/representation.md; interim: a step is then due). `head` gives the head's epoch per role key
/// (`RoleKey::ALL`) where the node holds it. Concurrent epochs are all
/// current, so a fork makes no step; a key of no held epoch (junk, or one this node never held)
/// makes one.
pub fn head_stale(a: &ThingEpochs, head: [Option<Epoch>; 3]) -> bool {
    RoleKey::ALL.into_iter().zip(head).any(|(r, h)| !h.is_some_and(|e| a.role(r.role()).is_current(&e)))
}
