//! What the node's own claim gives (spec/permissions.md §3 No secret taken back): a grantee or a
//! link's redeemer finds the claim of a commit on a thing before it holds its grant there (a
//! rotation superseded the epoch the grant was logged under), and takes the secrets of that
//! commit's boxes to its holders while it holds no grant on the thing of an own thing or a thing
//! it reads. Taking them opens the rotation's history, then the grant under the epoch it was
//! logged under; once the grant applies its roles judge the thing's secrets as everywhere else.
//!
//! Invariant (security): a claimed box gives its secret only while no grant on the thing of a
//! holder of this node (an own thing, a thing it reads) is held, applied, alive or ended, and
//! never again once one was (`settle` drops the claims). Who
//! writes the inputs: a claim is sealed to a holder's KEM key by whoever makes the commit, but
//! its boxes give a secret only once its `secrets.0` part applies (valid, judged as any box); a
//! removed holder whose removal this node holds holds a grant here, so takes nothing; one whose
//! removal it does not hold is boxed by no rotation made after the removal, so a claim reaches
//! only epochs made while it held its grant or concurrent with its removal, which a later
//! rotation supersedes.

use crate::engine::{Core, Tx};
use crate::error::{Error, Result};
use osis_base::{CommitId, Role, Tid};
use osis_store::Shred;

/// `cl/` + thing + role id + epoch n (u64 BE) + epoch nonce: a box at that epoch of the thing's
/// role, to a holder of this node, in a commit it opened by its own claim. Goes with the thing's
/// secrets (`forget`).
const CLAIMED: &[u8] = b"cl/";

fn key(t: &Tid, r: Role, e: &osis_crypto::Epoch) -> Vec<u8> {
    [CLAIMED, t.as_bytes(), &[r.id()], &e.n().to_be_bytes(), e.nonce()].concat()
}

/// Loads the claimed boxes (an open or reload).
pub(crate) fn load(tx: &mut Tx<'_>) -> Result<()> {
    let bad = || Error::Corrupt("claimed box");
    let rows = tx.scan_rows(CLAIMED, |k, _| {
        let n = osis_base::format::TID_LEN;
        let t = Tid::from_bytes(k.get(..n).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        let r = Role::from_id(u64::from(*k.get(n).ok_or_else(bad)?)).ok_or_else(bad)?;
        let en = u64::from_be_bytes(k.get(n + 1..n + 9).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        let nonce: [u8; 32] = k.get(n + 9..).ok_or_else(bad)?.try_into().map_err(|_| bad())?;
        Ok((t, r, osis_crypto::Epoch::new(en, nonce).map_err(|_| bad())?))
    })?;
    for (t, r, e) in rows {
        tx.core.ix.claimed.insert(t, (r, e));
    }
    Ok(())
}

/// Notes the boxes commit `id` (`blob`, opened by this node's own claim under a unit of `t`)
/// puts on `t` to this node's holders (`lost::ours`).
pub(crate) fn note(tx: &mut Tx<'_>, t: &Tid, blob: &osis_commit::CommitBlob, id: &CommitId) -> Result<()> {
    let boxes: Vec<(Role, osis_crypto::Epoch)> = crate::apply::keys::pending_secrets_writes(blob, id)
        .into_iter()
        .filter(|(x, _)| x == t)
        .flat_map(|(_, w)| w.boxes.into_keys())
        .filter(|k| super::lost::ours(tx.core, &k.holder.0))
        .filter_map(|k| Some((k.role, osis_keys::aspects::from_schema(&k.epoch).ok()?)))
        .collect();
    for (r, e) in boxes {
        if tx.core.ix.claimed.insert(*t, (r, e)) {
            tx.txn.put_local(&key(t, r, &e), &[], Shred::No)?;
        }
    }
    Ok(())
}

/// Drops the claimed boxes of `a`, with its secrets.
pub(crate) fn forget(tx: &mut Tx<'_>, a: &Tid) -> Result<()> {
    let all: Vec<(Role, osis_crypto::Epoch)> = tx.core.ix.claimed.get(a).into_iter().flatten().copied().collect();
    for (r, e) in all {
        tx.core.ix.claimed.remove(a, &(r, e));
        tx.txn.remove_local(&key(a, r, &e), Shred::Yes)?;
    }
    Ok(())
}

/// Drops the claimed boxes of each thing on which the node now holds a grant of its holders
/// (`grant_held`): from then on its roles judge the thing's secrets, so a later loss of that
/// holder (a thing it read, removed) never makes the claims give again.
pub(crate) fn settle(tx: &mut Tx<'_>) -> Result<()> {
    if tx.core.ix.claimed.keys_held().next().is_none() {
        return Ok(());
    }
    let done: Vec<Tid> = tx.core.ix.claimed.keys_held().copied().filter(|a| grant_held(tx.core, a)).collect();
    for a in done {
        forget(tx, &a)?;
    }
    Ok(())
}

/// The epochs of `a` whose boxes the node's own claim reached and that give it their secrets now
/// (the module's invariant): none once it holds a grant on `a` of an own thing or a thing it
/// reads, applied (`lost::was_ours`), the record grant among them.
pub(crate) fn gives<'c>(core: &'c Core, a: &Tid) -> Option<&'c std::collections::BTreeSet<(Role, osis_crypto::Epoch)>> {
    let claimed = core.ix.claimed.get(a).filter(|s| !s.is_empty())?;
    (!grant_held(core, a)).then_some(claimed)
}

/// Whether the node holds a grant on `a` of an own thing or a thing it reads: an applied grant
/// write, or the record grant (its mint admin one of them: a node through it takes nothing by a
/// claim).
fn grant_held(core: &Core, a: &Tid) -> bool {
    if core.mint_admin(a).is_some_and(|m| super::lost::was_ours(core, &m)) {
        return true;
    }
    let Some(on) = core.timelines().on(a) else { return false };
    on.held().any(|(w, _, op)| on.is_applied(&w) && op.holder.thing().is_some_and(|h| super::lost::was_ours(core, &h)))
}
