//! Holders as this node judges them (spec/keys.md §12): key access over the
//! grants for keys it holds (cached), a holder's held keysets, the recipient a box seals it
//! to, stale and keyless boxes of a thing, and the lowerings its keysets carry. The rules are
//! osis-keys' (`osis_keys::members`); this gathers their inputs.
//! A departure from a holder counts only as what this node may encrypt under
//! (`super::blocking`): sealing at a keyset is encrypting under it, and a joint box is held back
//! by departures only where every keyset it names misses one.

use crate::engine::State;
use crate::engine::{Core, Tx};
use crate::error::Result;
use crate::flows::secrets_in;
use osis_base::{CommitId, Role, Tid};
use osis_crypto::Epoch;
use osis_keys::{Grant, HolderKeys, Keysets, ROLES, Recipient, Seal};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The order of a grant for keys (spec/keys.md §2, key access): a grant by the write that began
/// its tenure (`None`: a record grant, since before every change, so never the one left
/// keyless), then a grant being written now.
type Order = (u8, Option<osis_perm::Point>);

/// The grants for keys this node holds (spec/keys.md §2, key access): each holder's tenure
/// on each thing with a timeline (`Timeline::tenure_since`, record grants included), and the
/// record grant of each of `also` without a timeline here (nothing wrote it: in force).
fn grants(core: &Core, also: &[Tid]) -> Vec<osis_keys::Grant<Order>> {
    let mut grants = Vec::new();
    for t in &core.timelines().things() {
        let Some(on) = core.timelines().on(t) else { continue };
        for (h, since) in on.tenure_since() {
            grants.push(Grant { order: (1, since), target: *t, holder: h });
        }
    }
    for t in also {
        if core.timelines().get(t).is_none()
            && let Some(a) = core.mint_admin(t)
        {
            grants.push(Grant { order: (1, None), target: *t, holder: a });
        }
    }
    grants
}

/// The keyless grants (target, holder) among those this node holds (`grants`,
/// `osis_keys::key_access`), kept by the timelines (`held::Timelines::keyless`).
pub(crate) fn key_access(core: &crate::engine::State) -> Arc<BTreeSet<(Tid, Tid)>> {
    core.timelines().keyless()
}

/// The keyless grants among the grants for keys of one component's timeline `tl`: each holder's
/// tenure on each thing (`Timeline::tenure_since_all`, record grants included), as
/// `grants` gathers them. A keyless grant closes a cycle of grants (`osis_keys::key_access`),
/// and a cycle lies in one component, so the union over components is the answer over all; a
/// grant on a thing holding none is on no cycle, so only those on holders are judged
/// (`Timeline::tenure_on_holders`): a thing minted and shared with nobody costs nothing here.
pub(crate) fn keyless_in(tl: &osis_perm::Timeline) -> BTreeSet<(Tid, Tid)> {
    let tenures = tl.tenure_on_holders(None);
    // counted: tests read that making a thing judges no component's grants anew
    osis_base::costs::count("keys: grants judged for key access", tenures.values().map(|on| on.len() as u64).sum());
    keyless_among(tenures)
}

/// Whether `h`'s grant on `a`, ended by the removal at `p`, had key access just before it: it
/// stood then and was no keyless grant among the grants for keys held over the writes before
/// `p` (`keyless_in`'s rule there; spec/keys.md §16 Retain). Invariant: it reads only
/// applied, permission-checked writes and `p`, the removal's own point, so a writer choosing `p`
/// gets the answer an honest removal written there would have.
pub(crate) fn keyed_before(tl: &osis_perm::Timeline, a: &Tid, h: &Tid, p: osis_perm::Point) -> bool {
    let tenures = tl.tenure_since_all(Some(p));
    tenures.get(a).is_some_and(|on| on.contains_key(h)) && !keyless_among(tenures).contains(&(*a, *h))
}

/// `keyless_in` over the writes before `p` alone: the keyless grants as they stood there.
#[cfg(test)]
pub(crate) fn keyless_before(tl: &osis_perm::Timeline, p: osis_perm::Point) -> BTreeSet<(Tid, Tid)> {
    keyless_among(tl.tenure_on_holders(Some(p)))
}

/// The keyless grants among the grants for keys `tenures` (per thing, each holder's tenure since).
fn keyless_among(tenures: BTreeMap<Tid, BTreeMap<Tid, Option<osis_perm::Point>>>) -> BTreeSet<(Tid, Tid)> {
    let mut grants = Vec::new();
    for (t, on) in tenures {
        for (h, since) in on {
            grants.push(Grant { order: (1, since), target: t, holder: h });
        }
    }
    osis_keys::key_access(grants)
}

/// `who`'s role on `a` now for keys (spec/keys.md §2, Holds: `At::KEYS`, every `until`
/// disregarded), over its record chain and through holders whose grants have key access
/// only (`key_skip`): a keyless grant gives no read through it (spec/keys.md
/// §12 Role cycles), and a destroyed thing holds nothing, so a party holding `a` only so has left it.
/// Read on walk `w`: this node's own timeline, or one side's (`held::Walk`).
pub(crate) fn role_for_keys(core: &crate::engine::State, w: &impl crate::engine::held::Walk, who: &Tid, a: &Tid) -> Option<Role> {
    w.roles_on(a, osis_perm::At::KEYS, &key_skip(core, w)).get(who).copied()
}

/// The grants for keys (target, holder) a role for keys does not pass through on walk `w`: its
/// keyless ones (`key_access` on this node's own) and those a destroyed thing holds (spec/keys.md §2, Holds; Closed). The
/// keyless set itself where nothing destroyed is named as a holder.
pub(crate) fn key_skip(core: &crate::engine::State, w: &impl crate::engine::held::Walk) -> Arc<BTreeSet<(Tid, Tid)>> {
    let keyless = w.keyless();
    let held = &core.ix.held;
    let gone: Vec<(Tid, Tid)> = core.ix.destroyed.iter().flat_map(|g| held.named_on(g).filter(|t| *t != g).map(|t| (*t, *g)).collect::<Vec<_>>()).collect();
    if gone.is_empty() {
        return keyless;
    }
    Arc::new(keyless.iter().copied().chain(gone).collect())
}

/// Whether holder `h` of `a` has key access to it: its grant is not keyless (spec/keys.md §2,
/// Key access). A holder not yet granted has it (`grant_keyless` judges the new grant).
pub(crate) fn keyed(core: &Core, a: &Tid, h: &Tid) -> bool {
    !key_access(core).contains(&(*a, *h))
}

/// Whether a grant of `holder` on `target` written now would be keyless (spec/keys.md §2 Holders for keys): a
/// held grant on `target` (`grant_holders`) keeps its tenure's judgement, a new one comes
/// after every grant held.
pub(crate) fn grant_keyless(core: &mut Core, target: &Tid, holder: &Tid) -> bool {
    if core.grant_holders(target).iter().any(|(m, _)| m == holder) {
        return key_access(core).contains(&(*target, *holder));
    }
    // the grants held with this one last, and the record grants of both ends (a holder whose
    // mint admin is the target closes a cycle through its record grant, though it holds nothing
    // yet)
    let mut gs = grants(core, &[*target, *holder]);
    gs.push(Grant { order: (2, None), target: *target, holder: *holder });
    osis_keys::key_access(gs).contains(&(*target, *holder))
}

/// The held keysets of role `r` of thing `m` (spec/keys.md §5 Holders' keysets): the valid ones
/// from `keysets`, and `k`, when it is none of those, as stale (`invalid`) where it is held
/// invalid.
pub(crate) fn keysets_of(tx: &mut Tx<'_>, m: &Tid, r: Role, k: Option<&Epoch>) -> Result<Keysets> {
    let mut out = Keysets::default();
    for (_, e, x) in tx.core.keysets_of(m).filter(|x| x.0 == r) {
        out.valid.insert(e, x.lists.clone());
    }
    if let Some(k) = k.filter(|k| !out.valid.contains_key(k) && tx.core.keyset_invalid(m, r, k)) {
        out.invalid.insert(*k);
    }
    Ok(out)
}

/// The fork lowerings (spec/validity.md §5.4, `Indexes::forks`) keyset `k` of role `r` of `m`
/// names, by its held valid bodies (spec/keys.md §5 Stale): those it carries and the causes its
/// left-out records name.
fn keyset_fork_lowerings(core: &Core, m: &Tid, r: Role, k: &Epoch) -> BTreeSet<CommitId> {
    let Some(v) = core.ix.keysets.get(&(*m, r, *k)) else { return BTreeSet::new() };
    v.lowerings.iter().chain(v.left_out.values().flat_map(|xs| xs.values()).flatten()).filter(|c| core.ix.forks.contains(*c)).copied().collect()
}

/// The fork lowerings epoch `e` of role `r` of `a` names (spec/keys.md §5 Stale): those its
/// keyset names, those each keyset a box of its rotation commit (`HeldKeyset::by`) at it names,
/// and those each epoch it lists names. Walks `e`'s whole list, each epoch once: asked only
/// while a fork is held.
fn named_fork_lowerings(core: &Core, a: &Tid, r: Role, e: &Epoch) -> BTreeSet<CommitId> {
    let (mut out, mut seen, mut todo) = (BTreeSet::new(), BTreeSet::new(), vec![*e]);
    while let Some(e) = todo.pop() {
        if !seen.insert(e) {
            continue;
        }
        osis_base::costs::count("rotation: epochs named", 1);
        out.extend(keyset_fork_lowerings(core, a, r, &e));
        let Some(v) = core.ix.keysets.get(&(*a, r, e)) else { continue };
        for s in v.by.iter().filter_map(|c| core.ix.sealed.get(&(*a, *c, r, e))) {
            for (m, ks) in &s.keysets {
                for k in ks {
                    out.extend(keyset_fork_lowerings(core, m, r, k));
                }
            }
        }
        todo.extend(v.lists.iter().copied());
    }
    out
}

/// The fork lowerings of the rotation duty on `a` (`departures::fork_duty`) that epoch `e` of
/// role `r` of `a` does not name (`named_fork_lowerings`): `e` is blocked where there is one,
/// they its causes. A derived role is due nothing (it never rotates; its epochs move with its
/// mint admin's, `role_boxed`).
pub(crate) fn fork_unnamed(core: &Core, a: &Tid, r: Role, e: &Epoch) -> BTreeSet<CommitId> {
    let due = super::departures::fork_duty(core, a);
    if due.is_empty() || super::role_boxed(core, a, r).is_none() {
        return BTreeSet::new();
    }
    let named = named_fork_lowerings(core, a, r, e);
    due.difference(&named).copied().collect()
}

/// The fork lowerings keyset `k` of `m` names that epoch `e` of role `r` of `a` does not
/// (spec/keys.md §5 Stale): a box put later at `e` naming `k` is stale where there is one, and
/// they are its causes (Left out). None while this node holds no fork.
///
/// Invariant: an epoch is of a side by its rotation commit alone (notes/forks-principle.md, A box
/// put later): a write names its epoch and nothing else of its readers, so a box put later that
/// gave `e` a reader of one side its names do not show would make that side's writes under `e`
/// read as shared, and the other side's history would hand them to the party the first removed
/// (ForkGrant `FG_waits`). Stale at every node holding the fork, whichever side it reads, so no
/// such node writes under `e`, and none puts such a box (`late_roles`): it rotates instead, and
/// the rotation commit's box names the lowering. Who writes the inputs: the box, a writer of
/// `a` or a holder of `e`, either of which can already force one rotation with a box at a
/// superseded keyset; `k`'s names, its rotator; `e`'s names, its rotator. A party this node's
/// reading removed writes none of them validly, and the rule moves no exclusion.
pub(crate) fn late_stale(core: &Core, a: &Tid, r: Role, e: &Epoch, m: &Tid, k: &Epoch) -> BTreeSet<CommitId> {
    if core.ix.forks.is_empty() {
        return BTreeSet::new();
    }
    let named = keyset_fork_lowerings(core, m, r, k);
    if named.is_empty() {
        return named;
    }
    let at = named_fork_lowerings(core, a, r, e);
    named.difference(&at).copied().collect()
}

/// The roles at which a grant or re-seal of `a` boxing `rcpt` into the current epochs of `a`
/// would put a box stale by `late_stale` (spec/keys.md §12 Seal): Seal gives no such box. The
/// holder is left out there, which blocks the epoch (`unrecorded_out`), so a node that may
/// rotate the role rotates it, a grant in its own commit.
pub(crate) fn late_roles(tx: &mut Tx<'_>, a: &Tid, rcpt: &Recipient) -> Result<BTreeSet<Role>> {
    let mut out = BTreeSet::new();
    if tx.core.ix.forks.is_empty() || rcpt.holder.is_public() {
        return Ok(out);
    }
    let Some(epochs) = tx.core.epochs(a) else { return Ok(out) };
    for r in ROLES.into_iter().filter(|r| *r <= rcpt.role) {
        let ks: Vec<Epoch> = rcpt.keys.keysets.get(&r).into_iter().flatten().map(|x| x.0).chain(rcpt.keys.own.get(&r).map(|x| x.0)).collect();
        if epochs.role(r).current().iter().any(|e| ks.iter().any(|k| !late_stale(tx.core, a, r, e, &rcpt.holder, k).is_empty())) {
            out.insert(r);
        }
    }
    Ok(out)
}

/// `rcpt` boxed below `role` only: `None` where nothing is left.
pub(crate) fn below(rcpt: Recipient, role: Role) -> Option<Recipient> {
    let top = ROLES.into_iter().filter(|r| *r < role && *r <= rcpt.role).max()?;
    let mut r = rcpt;
    r.role = top;
    r.keys.keysets.retain(|x, _| *x <= top);
    r.keys.own.retain(|x, _| *x <= top);
    Some(r)
}

/// The invalid commits writing `m`'s keyset `k` of `r`, held invalid (`Core::keyset_invalid`):
/// a stale box's causes (Left out).
fn invalid_writers(core: &Core, m: &Tid, r: Role, k: &Epoch) -> BTreeSet<CommitId> {
    core.ix.keysets_invalid.of(&(*m, r, *k)).iter().copied().collect()
}

/// Where a valid body of `m`'s keyset `k` of `r` is held and the keyset has not arrived
/// (`Core::keyset`: what it names is not held, or defeated), the commits whose writes of it its
/// bodies hold: a box put later at it is stale (spec/keys.md §5 Stale), and they are its causes.
fn unarrived(core: &Core, m: &Tid, r: Role, k: &Epoch) -> Option<BTreeSet<CommitId>> {
    core.ix.keysets.get(&(*m, r, *k)).filter(|_| core.keyset(m, r, k).is_none()).map(|x| x.by.clone())
}

/// Marks the epochs of thing `a` in `view` that wait here (`RoleEpochs::set_waiting`,
/// spec/keys.md §9 Established and current): those whose keyset is not taken in: a body of it is
/// noted, but it is not held (`Core::keyset`: its lowerings and causes), a keyset of a holder its
/// rotation commit's boxes name is not taken in (`Core::named_held`), a grant its rotation
/// commit rests on is not (`commit_rests`), or an epoch it lists waits. A random one with no
/// valid rotation commit held (`Indexes::epoch_intro` not `own`: no record, an invalid body's, or
/// only a snapshot's copy naming one) is marked unrecorded (`RoleEpochs::set_unrecorded`): so
/// every established one has its rotation commit held. An unrecorded epoch holds back no epoch
/// listing it (a reader skips a superseded epoch's rotation commit that no held write needs,
/// spec/history.md §4 Kept for keys); a write naming it waits (`RoleEpochs::settle_taken`).
///
/// Invariant: an epoch is established only with what its keyset names, so a node never takes in
/// a rotation that left a holder out or boxed it at a keyset it lacks while sealing that holder
/// at an older one, never reads a record void for want of its cause (LeftOut.tla `names`;
/// LO_voidunheld is the rule without the wait), and never seals a holder into an epoch whose
/// history hands on one it has not taken in (`tests_left_out::an_epoch_listing_a_waiting_one_waits`). The epoch waits
/// as a part does: supersedes nothing, so the records before it keep counting until it arrives
/// (its rotator holds all it names). Who writes the inputs: the keyset's writers; one naming what
/// never comes stalls only that epoch and those listing it, which its holders' rotations pass by
/// (a writer re-writing an honest keyset with such a name forces a rotation).
pub(crate) fn set_waiting(core: &State, a: &Tid, view: &mut osis_keys::ThingEpochs) {
    let mut judged = Judged::default();
    for r in ROLES {
        // ascending n: a keyset lists only epochs below its own, so each is judged after those
        let mut epochs: Vec<Epoch> = view.role(r).epochs().filter(|(_, i)| i.derived.is_none() && !i.established.is_some_and(osis_keys::Provenance::sticky)).map(|(e, _)| *e).collect();
        epochs.sort_by_key(|e| (e.n(), *e));
        let mut found: BTreeSet<Epoch> = BTreeSet::new();
        for e in epochs {
            // with no record, or no rotation commit held (its own body writing the record): not
            // established, and no epoch listing it waits on it
            let Some(intro) = core.ix.epoch_intro.get(&(*a, r, e)).filter(|i| i.own) else {
                view.role_mut(r).set_unrecorded(&e);
                if unbacked_taken(core, a, r, &e) {
                    view.role_mut(r).set_unbacked(&e, r == Role::Read && core.ix.writes_at.contains_key(&(*a, e)));
                }
                continue;
            };
            // and one listing an epoch that waits here: its history hands that epoch on
            let lists = core.ix.keysets.get(&(*a, r, e)).is_some_and(|v| v.lists.iter().any(|j| found.contains(j)));
            if lists || waiting(core, a, r, &e) || !commit_rests(core, &mut judged, a, r, &intro.commit) {
                found.insert(e);
            }
        }
        for e in found {
            view.role_mut(r).set_waiting(&e);
        }
    }
    // counted: scale tests read how many grant writes judging the epochs' paths reads
    osis_base::costs::count("keys: path writes read", judged.read);
}

/// Whether epoch `e` of role `r` of `a`, with no valid rotation commit held, takes writes in
/// (spec/keys.md §9 Taken in for writes): an invalid rotation commit writing its keyset is held,
/// every lowering and cause that keyset names is held and not defeated, and each holder's keyset
/// its boxes at `e` name is taken in (`Core::named_held`: one the other side's rotation made is
/// not, as for an established epoch, `waiting`). Its rotator's
/// authority is not read: whatever it was, the epoch is never current here, so no node knowing
/// that encrypts under it, and a write made under it was made by a writer that judged it current
/// (its rotation valid then: a lowering it had not received invalidated it since) or that could
/// hand its plaintext to the rotator anyway. A keyset naming a lowering this reading defeats is
/// the other side's: its writes wait (spec/validity.md §5.4). Model: core/test/tla/keys
/// `CutEpoch.tla`.
fn unbacked_taken(core: &crate::engine::State, a: &Tid, r: Role, e: &Epoch) -> bool {
    core.keyset_invalid(a, r, e)
        && core.ix.keysets_invalid_names.get(&(*a, r, *e)).is_none_or(|cs| cs.iter().all(|c| core.cause_held(c)))
        && core.ix.sealed_invalid.get(&(*a, r, *e)).is_none_or(|ks| ks.iter().all(|(m, k)| core.named_held(m, r, k)))
}

/// Whether epoch `e` of role `r` of `a` waits for what its own keyset names (`set_waiting`).
fn waiting(core: &crate::engine::State, a: &Tid, r: Role, e: &Epoch) -> bool {
    if !core.ix.keysets.contains_key(&(*a, r, *e)) {
        return false;
    }
    let Some(k) = core.keyset(a, r, e) else { return true };
    // the keysets its rotation commit's boxes name (a snapshot's copies by their stamps)
    k.by.iter().filter_map(|c| core.ix.sealed.get(&(*a, *c, r, *e))).any(|s| s.keysets.iter().any(|(m, ks)| ks.iter().any(|k| !core.named_held(m, r, k))))
}

/// The holders of `a` for keys a box of role `r` to which goes past their key access: those
/// whose grant on `a` is keyless (a box above their role for keys is a lowering's departure, not
/// a key cycle). None in the usual case, with no cycle among the grants held.
pub(super) fn keyless_holders(core: &Core, a: &Tid) -> BTreeSet<Tid> {
    let keyless = key_access(core);
    if keyless.is_empty() {
        return BTreeSet::new();
    }
    core.key_holders(a).into_iter().map(|(h, _)| h).filter(|h| keyless.contains(&(*a, *h))).collect()
}

/// The tainted keysets of role `r` of thing `a` (spec/keys.md §5, Tainted): the epochs at
/// which `a`'s `secrets.0` state boxes a holder past its key access to it (`keyless_holders`,
/// `osis_keys::boxing_keyless`), which for a thing this node may rotate its knowing re-key
/// leaves. `a`'s `secrets.0` is read only when such a holder exists.
fn tainted(tx: &mut Tx<'_>, a: &Tid, r: Role) -> Result<BTreeSet<Epoch>> {
    // a box to a holder that departed is a departure from `a` (its own rotators' covers rule),
    // not a key cycle
    let none = keyless_holders(tx.core, a);
    if none.is_empty() {
        return Ok(BTreeSet::new());
    }
    let s = secrets_in(tx, a)?;
    let boxes: Vec<(Tid, Epoch)> = s.boxes.iter().map(|x| x.0).filter(|k| k.role == r).filter_map(|k| Some((k.holder.0, osis_keys::aspects::from_schema(&k.epoch).ok()?))).collect();
    Ok(osis_keys::boxing_keyless(boxes, |h| none.contains(h)))
}

/// The anchors of holder `m` for role `r` of `a` (spec/keys.md §5 Holders' keysets): the epochs of `m`
/// the boxes to it of role `r` at `a`'s current epochs name.
fn anchors(tx: &mut Tx<'_>, a: &Tid, m: &Tid, r: Role) -> Result<BTreeSet<Epoch>> {
    let Some(epochs) = tx.core.epochs(a) else { return Ok(BTreeSet::new()) };
    let s = secrets_in(tx, a)?;
    Ok(s.boxes
        .iter()
        .filter(|(k, _)| k.holder == osis_base::Weak(*m) && k.role == r)
        .filter(|(k, _)| osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|e| epochs.role(r).is_current(&e)))
        .flat_map(|(_, b)| osis_keys::box_keysets(b))
        .collect())
}

/// The keysets of holder `m` of role `r` that `a` leaves it out at (spec/keys.md §12,
/// Left out), each with its causes: those held valid that a record at a current epoch of `r` of
/// `a` (`records_at`: taken in, so every cause is held) records for `m` with a cause in force
/// here (`in_force`). Each is blocked by a box (`box_blocked`, `seal_blocked`), so Seal leaves `m`
/// out at it.
///
/// Invariant: a record is evidence, not a verdict. Its effect is re-derived here from the commits
/// it names, so a record whose every cause this node holds and judges void (a departure ended by
/// a regrant or its invalidity, a grant given key access) counts nothing; one in force by a
/// rotation commit keeps `m` out until `m` re-keys (`in_force`). Who writes it: any writer of `a`, naming any
/// keyset and any commits; a false record counts only while a commit it names is a cause in force
/// here, so it can keep `m` out only at that keyset, until `m` rotates
/// (`rekey_due`) or leaves `a`.
pub(crate) fn left_out_at(tx: &mut Tx<'_>, a: &Tid, m: &Tid, r: Role) -> Result<BTreeMap<Epoch, BTreeSet<CommitId>>> {
    let mut out = BTreeMap::new();
    let Some(epochs) = tx.core.epochs(a) else { return Ok(out) };
    let mut recs: BTreeMap<Epoch, BTreeSet<CommitId>> = BTreeMap::new();
    for e in epochs.role(r).current() {
        for (q, c) in records_at(tx, a, r, &e)?.remove(m).unwrap_or_default() {
            recs.entry(q).or_default().extend(c);
        }
    }
    if recs.is_empty() {
        return Ok(out);
    }
    let held: BTreeSet<Epoch> = tx.core.keysets_of(m).filter(|x| x.0 == r).map(|x| x.1).collect();
    for (q, causes) in recs.into_iter().filter(|(q, _)| held.contains(q)) {
        let mut counts = false;
        for c in &causes {
            if in_force(tx, c)? {
                counts = true;
                break;
            }
        }
        if counts {
            out.insert(q, causes);
        }
    }
    Ok(out)
}

/// Whether left-out cause `c`, held here, is in force (spec/keys.md §11, Left out at): a commit writing
/// a keyset (a rotation) while held, valid or not: valid, its keyset supersedes what it lists or
/// is an epoch a departed party holds; invalid, it is a keyset no box may name; any other while
/// one of its grant writes is a departure's that its holder still has here, other than this
/// node's own (`super::others`), or a grant still keyless here.
///
/// Invariant: a cause stops being in force only where this node can show what it showed is gone. An
/// grant write's departure ends with a regrant or its invalidity, a keyless grant with key
/// access, each judged by this node's own walk over held commits; a commit writing a keyset as
/// well (a removal's own rotation) is in force as a rotation, since a record does not say which of
/// its writes it was named for. A keyset proves its block by
/// existing: invalid, a reader lacking what invalidates it would find it valid, so validity
/// cannot end it either way; the record it keeps ends with `m`'s re-key (`rekey_due`). Who
/// writes it: anyone; a hostile record naming any held rotation counts as one naming a cause in force,
/// departure does, one rotation of `m` per record.
fn in_force(tx: &mut Tx<'_>, c: &CommitId) -> Result<bool> {
    if writes_keyset(tx.core, c) {
        return Ok(true);
    }
    if let Some(rc) = tx.core.ix.held.grant_commit(c).cloned() {
        let keyless = key_access(tx.core);
        for op in &rc.ops {
            let Some(h) = op.holder.thing() else { continue };
            if keyless.contains(&(op.target, h)) {
                return Ok(true);
            }
            // grant departures alone: reader boxes count by this rule (`readers::counted`)
            let deps = super::departures::grant_departures(tx, &op.target)?;
            let wrote = |d: &osis_keys::Departure| d.holder == h && d.grant.as_ref().is_some_and(|e| e.writes.iter().any(|w| w.key.commit == *c));
            if super::others(tx.core, &op.target, None, deps).iter().any(wrote) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// The rotation commit of keyset `e` of role `r` of `x` (a left-out cause, spec/keys.md §12
/// Sealing), from its record in `x`'s `keys.0` state (`Indexes::epoch_intro`); with none there (a
/// reset of the field dropped it), the commit of its earliest held valid body
/// (`HeldKeyset::since`).
pub(crate) fn keyset_commit(core: &Core, x: &Tid, r: Role, e: &Epoch) -> Option<CommitId> {
    core.ix.epoch_intro.get(&(*x, r, *e)).map(|v| v.commit).or_else(|| core.keyset(x, r, e).and_then(|k| k.since).map(|p| p.commit))
}

/// Whether held commit `c` has a `keys.0` part writing a keyset (`Indexes::keyset_parts`).
pub(super) fn writes_keyset(core: &Core, c: &CommitId) -> bool {
    core.ix.commits.get(c).is_some_and(|m| m.view.aspects.iter().any(|a| a.ak.as_str() == "keys.0" && core.ix.keyset_parts.get(&a.tid).is_some_and(|s| s.contains(c))))
}

/// Re-key (spec/keys.md §13, Re-key): whether `a` leaves its holder `m`, holding `r` or
/// more on `a` for keys with key access, out of `r` at a current keyset of `m`
/// (`out_at_current`). A node that may rotate `r` of `m` rotates it at the end of a complete
/// pass of `a`'s units: the fresh keyset is recorded nowhere, so `a` re-seals `m` there.
///
/// Invariant (hostile inputs): it makes `m`'s rotators rotate `m` only, as any rotation of `m`,
/// boxing `m`'s holders for keys and no one else, so it hands no party anything a rotation of `m`
/// would not; a party removed from `m` holding its old keys gains nothing. A record is written
/// by a writer of `a`: each of its rotations of `a` recording a current keyset of `m` with a
/// cause in force forces at most one rotation of `m` per rotator of `m`, after
/// which that keyset is no longer current; a hostile writer's end with its removal from `a`.
/// `m`'s keysets and `a`'s holders are read only where a record counts.
pub(crate) fn rekey_due(tx: &mut Tx<'_>, a: &Tid, m: &Tid, r: Role) -> Result<bool> {
    if !out_at_current(tx, a, m, r)? {
        return Ok(false);
    }
    Ok(tx.core.key_holders(a).into_iter().any(|(h, role)| h == *m && role >= r && keyed(tx.core, a, m)))
}

/// Whether `a` leaves `m` out of `r` at a current keyset of `m` (`left_out_at`): a held valid
/// one no other held valid keyset lists, and none this node's view of `m` holds superseded
/// (by a history box, at a node holding its secret). Read by the re-key
/// (`rekey_due`) and by reader boxes (`readers::counted`); it reads no boxes.
pub(crate) fn out_at_current(tx: &mut Tx<'_>, a: &Tid, m: &Tid, r: Role) -> Result<bool> {
    let out = left_out_at(tx, a, m, r)?;
    if out.is_empty() {
        return Ok(false);
    }
    let held = keysets_of(tx, m, r, None)?;
    let listing: Vec<&BTreeSet<Epoch>> = held.valid.values().collect();
    // and none this node's view of `m` holds superseded (spec/keys.md §1 Supersedes)
    let view = tx.core.epochs(m);
    let current = |q: &Epoch| held.valid.contains_key(q) && !listing.iter().any(|l| l.contains(q)) && !view.as_ref().is_some_and(|v| v.role(r).superseded(q));
    Ok(out.keys().any(current))
}

/// How a rotation, grant or re-seal of a thing boxes one holder (`sealed`).
pub(crate) enum Sealed {
    /// These boxes.
    Boxed(Recipient),
    /// Nothing: left out until re-sealed (no key access, keys or keyset to seal to, or one the
    /// sealer may not encrypt under).
    Out,
}

/// Holder `m` of `a`, holding `role`, as a rotation, grant or re-seal of `a` by `who` (this node,
/// or a link key it signs as) boxes it (spec/keys.md §12 Sealing), up to `role`, none without key
/// access (`keyed`): per role, at the keysets Seal gives
/// (`osis_keys::seal_keyset`): one, symmetric where this node holds that
/// established epoch's secret, or several jointly; cut at the first role with none or whose box
/// `who` may not make (`seal_blocked`: a departure from `m` it knows that keyset, or every keyset
/// of a joint box, does not cover, say, or a keyset `a` leaves `m` out at), left out of it and
/// the roles above.
pub(crate) fn sealed(tx: &mut Tx<'_>, who: &Tid, a: &Tid, m: &Tid, role: Role) -> Result<Sealed> {
    if !keyed(tx.core, a, m) {
        return Ok(Sealed::Out);
    }
    let Some(role) = seal_role(tx.core, a, m, role) else { return Ok(Sealed::Out) };
    sealed_granted(tx, who, a, m, role)
}

/// `sealed` for a re-seal of `a`, its boxes put later into `a`'s current epochs: below the
/// first role a box would be stale at (`late_roles`).
pub(crate) fn sealed_later(tx: &mut Tx<'_>, who: &Tid, a: &Tid, m: &Tid, role: Role) -> Result<Sealed> {
    let Sealed::Boxed(r) = sealed(tx, who, a, m, role)? else { return Ok(Sealed::Out) };
    Ok(match late_roles(tx, a, &r)?.first() {
        Some(x) => below(r, *x).map_or(Sealed::Out, Sealed::Boxed),
        None => Sealed::Boxed(r),
    })
}

/// The role up to which this node seals holder `m` of `a`, holding `role` (spec/keys.md §2 Key
/// access, Taken in for keys): `role`, but where `m`'s tenure on `a` began with a grant write,
/// at most what the newest write of it taken in gives (`write_keyed`), none while no write of it
/// is.
///
/// Invariant: nobody seals a holder on the strength of a grant write whose boxes name a keyset
/// it lacks, or whose record it cannot judge: a node holding such a grant seals no older keyset
/// of the holder in its place (spec/keys.md §12 Carried), as a node without the grant seals
/// nothing. The tenure waits; it is no keyless grant and no departure (`keyed`, Holds read
/// every applied write), so the holder's boxes stand and nothing re-keys for it. Who writes the
/// inputs: the grant's writer, its boxes and records; a write naming what never comes caps the
/// holder at what the writes before it give, so a hostile writer's write takes away nothing an
/// earlier honest one gave.
pub(crate) fn seal_role(core: &State, a: &Tid, m: &Tid, role: Role) -> Option<Role> {
    match seal_caps(core, a).get(m) {
        Some(cap) => (*cap).min(Some(role)),
        None => Some(role),
    }
}

/// The holders of `a` this node seals below their role for keys (`seal_role`), each with what
/// the newest write of its tenure taken in gives. A memo (`secrets::Views::seal_caps`).
pub(crate) fn seal_caps(core: &State, a: &Tid) -> Arc<BTreeMap<Tid, Option<Role>>> {
    core.key_views.seal_caps.get(a, || {
        let mut out = BTreeMap::new();
        let holders: BTreeSet<Tid> = match core.timelines().on(a) {
            Some(on) => on.holders_held().copied().collect(),
            None => return Arc::new(out),
        };
        let mut judged = Judged::default();
        for h in holders {
            if let Some(k) = tenure_keys(core, &mut judged, &h, a, None)
                && (k.capped || k.taken.is_none())
            {
                out.insert(h, k.taken);
            }
        }
        Arc::new(out)
    })
}

/// The caps for keys of the grants into `a` at `ts`, each named (target, holder): `seal_caps` of
/// `a` and of each thing reaching it. Empty where nothing reaching `a` is sealed below its role.
pub(crate) fn caps_into(core: &State, a: &Tid, ts: osis_base::Ts) -> BTreeMap<(Tid, Tid), Option<Role>> {
    let (reach, _) = core.timelines().roles_now(a, ts);
    reach.keys().chain([a]).flat_map(|t| seal_caps(core, t).iter().map(|(h, c)| ((*t, *h), *c)).collect::<Vec<_>>()).collect()
}

/// What a holder's tenure on a thing gives for keys (`tenure_keys`).
struct TenureKeys {
    /// The role the newest write of the tenure taken in for keys gives (`None`: none is).
    taken: Option<Role>,
    /// Whether a write of the tenure after that one is not taken in.
    capped: bool,
    /// The role the tenure's newest write gives.
    role: Option<Role>,
}

/// Grant writes already judged taken in for keys, by (commit, holder, thing): one judgement per
/// write per caller, however many paths rest on it; and the grant writes read judging them.
#[derive(Default)]
pub(crate) struct Judged {
    by: BTreeMap<(CommitId, Tid, Tid), bool>,
    read: u64,
}

/// What `h`'s tenure on `t` just before `before` (`None`: now) gives for keys (spec/keys.md §12
/// Taken in for keys): its applied grant writes since the last that ended a tenure, each judged
/// by `write_keyed`. `None` where the tenure counts whole (it began with `t`'s creation) or no
/// write holds it.
fn tenure_keys(core: &State, judged: &mut Judged, h: &Tid, t: &Tid, before: Option<osis_perm::Point>) -> Option<TenureKeys> {
    let (whole, mut ws) = {
        let on = core.timelines().on(t)?;
        let whole = on.grants().records().mint_admin(t) == Some(*h);
        let mut read = 0;
        let ws: Vec<(osis_perm::Point, osis_perm::RoleCommit, Option<osis_perm::Grant>)> = on
            .held_by(*h)
            .inspect(|_| read += 1)
            .filter(|(w, mc, _)| before.is_none_or(|b| mc.point() < b) && on.is_applied(w))
            .map(|(_, mc, op)| (mc.point(), mc.clone(), op.grant))
            .collect();
        judged.read += read;
        (whole, ws)
    };
    ws.sort_by_key(|(p, _, _)| *p);
    // the tenure: the writes after the last that ended one (spec/permissions.md §2.2)
    let from = ws.iter().rposition(|(_, _, g)| g.is_none_or(|g| g.says_retain()));
    if from.is_none() && whole {
        return None;
    }
    let tenure = ws.get(from.map_or(0, |i| i + 1)..).unwrap_or_default();
    if tenure.is_empty() {
        return None;
    }
    let mut out = TenureKeys { taken: None, capped: false, role: None };
    for (_, mc, g) in tenure {
        let role = super::departures::key_role(g.as_ref());
        out.role = role;
        if write_keyed(core, judged, mc, h, t) {
            (out.taken, out.capped) = (role, false);
        } else {
            out.capped = true;
        }
    }
    Some(out)
}

/// Whether `mc`'s grant write on holder `h` of `t` is taken in for keys here (spec/keys.md §12
/// Taken in for keys): its boxes and records are (`write_taken`), and so is each grant its path
/// rests on (`path_keyed`).
///
/// Invariant (security, notes/forks-principle.md, Roles and keys): no key reaches a holder
/// through a grant the node takes in for its role alone, however many grants removed: a grant
/// made on the other side gives its holder the role and no keys, so nothing written through that
/// role gives keys either. Who writes the inputs: each hop's grant, by its granter. A write after
/// `mc` changes nothing `mc` rests on, so no later write, hostile or across sides, takes keys from
/// a grant made through an earlier holder.
fn write_keyed(core: &State, judged: &mut Judged, mc: &osis_perm::RoleCommit, h: &Tid, t: &Tid) -> bool {
    if let Some(v) = judged.by.get(&(mc.id, *h, *t)) {
        return *v;
    }
    let ok = write_taken(core, &mc.id, t, h) && path_keyed(core, judged, &hops(mc.author, mc.path_to(t), t), mc.point(), None);
    judged.by.insert((mc.id, *h, *t), ok);
    ok
}

/// Whether each grant a commit at `at` rests on along `hops` is taken in for keys as it stood
/// when the commit applied (spec/keys.md §12 Taken in for keys): per hop (x, u), x's tenure on u
/// just before `at` sealed at its full role, or at `need` where its role is above it
/// (`tenure_keys`). A hop's writes all come before `at`, so the judgement ends.
fn path_keyed(core: &State, judged: &mut Judged, hops: &[Tid], at: osis_perm::Point, need: Option<Role>) -> bool {
    hops.iter().zip(hops.iter().skip(1)).all(|(x, u)| tenure_keys(core, judged, x, u, Some(at)).is_none_or(|k| k.taken >= need.min(k.role).or(k.role)))
}

/// The members of the path `listed` a commit by `author` states to `t`, its author first and `t`
/// last: each consecutive pair a hop, a grant of the first on the second (spec/permissions.md
/// §1.4 Path). A self-removal's last hop is the grant it lowers, which it rests on as any write
/// on a grant does.
fn hops(author: Tid, listed: &[Tid], t: &Tid) -> Vec<Tid> {
    std::iter::once(author).chain(listed.iter().copied()).chain(std::iter::once(*t)).collect()
}

/// Whether commit `c`'s grant write on holder `m` of `a` is taken in for keys here
/// (`seal_role`): each box to `m` it wrote on `a` (`Indexes::sealed`: its held valid `secrets.0`
/// part, or a snapshot's copy) names keysets of `m` taken in (`Core::named_held`), and
/// each left-out record for `m` its held valid `keys.0` part puts is taken in
/// (`Indexes::out_causes`, `record_taken`). A part not held names nothing here: one with a box
/// naming a keyset not taken in is kept (`retention::role_keeps`).
fn write_taken(core: &State, c: &CommitId, a: &Tid, m: &Tid) -> bool {
    let boxes = core.sealed_by(a, c).all(|((r, _), s)| s.keysets.get(m).is_none_or(|ks| ks.iter().all(|k| core.named_held(m, r, k))));
    boxes && core.ix.out_causes.get(&(*a, *c, *m)).is_none_or(|cs| cs.iter().all(|x| core.cause_held(x)))
}

/// Whether held commit `c`, the rotation commit of an epoch of `a`'s role `r`, rests on the grants
/// its stated path runs through, taken in for keys as they stood when it applied at what rotating
/// `r` needs (spec/keys.md §9 Established, the path condition; `rests`): else the epoch waits. A
/// role commit never states the split form (spec/wire.md §4). A freezing grant by a reader
/// (spec/keys.md §3) rests on its read hops whole.
///
/// Invariant (security, notes/forks-principle.md, Roles and keys, Through the role): rotating
/// needs only the role, never a secret, so a rotation through a grant made on the other side of
/// a fork would give its rotator keys: that side would take the epoch in, write under it and
/// add the earlier epochs to its history. A grant not taken in for keys gives its holder nothing
/// to read, so neither does a rotation through it. The epoch is judged by its rotation commit
/// alone, whose own body wrote its record (`refresh_intro`): a re-write or a snapshot of it never
/// stands in, since a writer through such a grant may key any epoch, and a snapshot's dot may
/// name any commit. Who writes the inputs: each hop's grant, by its granter, and the path, by
/// the rotator, whose own epochs alone wait on it.
fn commit_rests(core: &State, judged: &mut Judged, a: &Tid, r: Role, c: &CommitId) -> bool {
    let Some(m) = core.ix.commits.get(c) else { return false };
    let h = &m.header;
    let osis_commit::Paths::One(p) = &h.path else { return false };
    rests(core, judged, a, r, h.author, p.to(a), osis_perm::Point { ts: h.ts, node: h.author, commit: *c })
}

/// Whether a commit by `author` at `at` stating path `listed` to `a` rests on grants taken in
/// for keys at what rotating `a`'s role `r` needs (spec/keys.md §2 Who rotates; `path_keyed`): a
/// grant above that role is judged only up to it, as "may rotate" counts it, so an honest
/// rotator's epoch does not wait at its own node.
pub(crate) fn rests(core: &State, judged: &mut Judged, a: &Tid, r: Role, author: Tid, listed: &[Tid], at: osis_perm::Point) -> bool {
    let need = if r == Role::Admin { Role::Admin } else { Role::Write };
    path_keyed(core, judged, &hops(author, listed, a), at, Some(need))
}

/// `sealed` for a grant of `role` to `m` with key access (`grant_keyless` judged it): up to
/// `role` itself, which the grant's own grant gives `m`.
pub(crate) fn sealed_granted(tx: &mut Tx<'_>, who: &Tid, a: &Tid, m: &Tid, role: Role) -> Result<Sealed> {
    let mut sealed = sealing_at(tx, who, a, m, role)?;
    if let Sealed::Boxed(r) = &mut sealed {
        r.floor = super::floors::holder_floor(tx.core, a, m);
    }
    Ok(sealed)
}

/// `sealed` at `role` as given (key access judged by the caller), the recipient's floor 0.
fn sealing_at(tx: &mut Tx<'_>, who: &Tid, a: &Tid, m: &Tid, role: Role) -> Result<Sealed> {
    // the public holds no keys: boxed in clear at every role it holds,
    // with no keyset, block or left-out record (spec/keys.md §4 Boxes, Holders)
    if m.is_public() {
        return Ok(Sealed::Boxed(Recipient::public(role, 0)));
    }
    let own = tx.core.epochs(m);
    let deps = super::departures(tx, m)?;
    let (mut keysets, mut secrets, mut top) = (BTreeMap::new(), BTreeMap::new(), None);
    for r in ROLES.into_iter().filter(|r| *r <= role) {
        let held = keysets_of(tx, m, r, None)?;
        let anchors: BTreeSet<Epoch> = anchors(tx, a, m, r)?;
        // a candidate carries a KEM key or its secret is held here (spec/keys.md §12 Seal). A
        // candidate below a KEM-less one is stale: `m` is left out (blocked by a box), never
        // sealed where a party removed since may be
        let bare: BTreeSet<Epoch> = held.valid.keys().filter(|k| tx.core.keyset(m, r, k).is_none_or(|x| x.kem_in.is_none()) && own.as_ref().is_none_or(|e| !e.role(r).is_established(k) || e.role(r).secret(k).is_none())).copied().collect();
        let skip: BTreeSet<Epoch> = tainted(tx, m, r)?.union(&bare).copied().collect();
        let seal = osis_keys::seal_keyset(&held, &anchors, &skip);
        // a holder whose current secret this node holds (a mint admin, its rotator going
        // through it) is boxed symmetrically at its newest current epoch where Seal's keysets give
        // none or one this node holds superseded: a derived epoch has no keyset, and moves with
        // its own mint admin's (spec/keys.md §12 Seal)
        let newest = own.as_ref().and_then(|e| e.role(r).newest_held().map(|(k, s)| (k, s.secret().clone()))).filter(|(k, _)| !skip.contains(k));
        let by_view = match (&seal, &newest) {
            (_, None) => None,
            (Seal::Out, Some(n)) => Some(n.clone()),
            (Seal::At(ks), Some(n)) => own.as_ref().filter(|e| ks.iter().any(|k| e.role(r).superseded(k))).map(|_| n.clone()),
        };
        if let Some((k, secret)) = by_view {
            if !seal_blocked(tx, who, a, m, r, &BTreeSet::from([k]), &deps)?.is_empty() {
                break;
            }
            secrets.insert(r, (k, secret));
            top = Some(r);
            continue;
        }
        let Seal::At(ks) = seal else { break };
        if !seal_blocked(tx, who, a, m, r, &ks, &deps)?.is_empty() {
            break;
        }
        let (mut row, mut wrap) = (Vec::new(), None);
        for k in &ks {
            let secret = own.as_ref().filter(|e| e.role(r).is_established(k)).and_then(|e| e.role(r).secret(k)).cloned();
            let written = crate::apply::keys::keyset_kem(tx, m, r, k)?;
            let Some(kem) = written.or_else(|| secret.as_ref().map(|s| s.kem().public().clone())) else { break };
            row.push((*k, kem));
            if wrap.is_none() {
                wrap = secret.map(|s| (*k, s.secret().clone()));
            }
        }
        if row.len() < ks.len() {
            break;
        }
        keysets.insert(r, row);
        secrets.extend(wrap.map(|p| (r, p)));
        top = Some(r);
    }
    Ok(top.map_or(Sealed::Out, |role| Sealed::Boxed(Recipient { holder: *m, role, keys: HolderKeys { keysets, own: secrets }, floor: 0 })))
}

/// The keysets `ks` Seal gives for `m` at `r` that leave `m` out of `a` (`super::joint_blocked`):
/// a box naming them is encrypting under each (`super::blocking`), and a joint one opens only for
/// a holder of every one, so it waits on a missed departure only when every keyset misses one; a
/// keyset `a` leaves `m` out at (`left_out_at`) is blocked by a box.
fn seal_blocked(tx: &mut Tx<'_>, who: &Tid, a: &Tid, m: &Tid, r: Role, ks: &BTreeSet<Epoch>, deps: &[osis_keys::Departure]) -> Result<BTreeSet<Epoch>> {
    let out = left_out_at(tx, a, m, r)?;
    let held = keysets_of(tx, m, r, None)?;
    let mut why = BTreeMap::new();
    for k in ks {
        if out.contains_key(k) || osis_keys::stale(k, &held, &BTreeSet::new()) || stale_unwritten(tx.core, m, r, k, &held).is_some() {
            why.insert(*k, super::Block::Box);
        } else if let Some((b, _)) = super::blocking(tx, who, m, r, k, deps, super::Walk::Encrypt)? {
            why.insert(*k, b);
        }
    }
    Ok(super::joint_blocked(why, ks.len()))
}

/// The holders of `a` as a rotation by `who` boxes them, and what it records of the holders
/// it leaves out (`super::recipients`).
pub(crate) struct Boxing {
    pub(crate) holders: Vec<Recipient>,
    pub(crate) left_out: osis_keys::LeftOut,
}

/// What a rotation of `a` by `who` records of holder `m`, holding `role`, that it boxes
/// only up to `boxed` (`None`: not at all) (spec/keys.md §12, Left out): at each role above, each
/// held valid keyset of `m` blocked at the rotator that no current keyset reaches through blocked
/// ones, with the causes its judgement read (`super::blocking`), and the keysets `a`'s current keysets of that role
/// record already with theirs, a keyset recorded twice taking the union, less those another of
/// them descends from (a holder left out across rotations records its frontier, not its
/// history).
///
/// Invariant: every block has a cause, and every record names only commits the rotator's own
/// judgement read, so at a node holding them they block what they blocked at the rotator, and
/// stop where that node can show what they showed is gone (`in_force`).
pub(crate) fn left_out(tx: &mut Tx<'_>, who: &Tid, a: &Tid, m: &Tid, role: Role, boxed: Option<Role>, out: &mut osis_keys::LeftOut) -> Result<()> {
    // the public holds no keys: never left out (`sealing_at` boxes it whole)
    if m.is_public() {
        return Ok(());
    }
    let deps = super::departures(tx, m)?;
    for r in ROLES.into_iter().filter(|r| *r <= role && Some(*r) > boxed) {
        let mut ks: BTreeMap<Epoch, BTreeSet<CommitId>> = BTreeMap::new();
        if let Some(epochs) = tx.core.epochs(a) {
            for e in epochs.role(r).current() {
                for (q, c) in records_at(tx, a, r, &e)?.remove(m).unwrap_or_default() {
                    ks.entry(q).or_default().extend(c);
                }
            }
        }
        let held = keysets_of(tx, m, r, None)?;
        // current as `rekey_due` reads it: listed by no held valid keyset, superseded by no
        // history box this node holds
        let view = tx.core.epochs(m);
        let current: Vec<Epoch> = held.valid.keys().filter(|q| !held.valid.values().any(|l| l.contains(q)) && !view.as_ref().is_some_and(|v| v.role(r).superseded(q))).copied().collect();
        // down the lists from the current keysets to the first blocked on each path: every held
        // keyset the epoch's judgement reads (spec/keys.md §11, left out with nothing recorded)
        let (mut todo, mut seen) = (current, BTreeSet::new());
        while let Some(k) = todo.pop() {
            if !seen.insert(k) {
                continue;
            }
            if let Some((_, causes)) = super::blocking(tx, who, m, r, &k, &deps, super::Walk::Encrypt)? {
                ks.entry(k).or_default().extend(causes);
            } else if let Some(l) = held.valid.get(&k) {
                todo.extend(l.iter().filter(|q| held.valid.contains_key(*q)).copied());
            }
        }
        if ks.is_empty() {
            continue;
        }
        let frontier: BTreeMap<Epoch, BTreeSet<CommitId>> = ks.iter().filter(|(q, _)| !ks.keys().any(|x| x != *q && held.descends(x, q))).map(|(q, c)| (*q, c.clone())).collect();
        out.entry(r).or_default().insert(*m, frontier);
    }
    Ok(())
}

/// The holders of `a` epoch `e` of role `r` leaves out with nothing recorded (spec/keys.md §11,
/// Encrypting under): holding `r` or more for keys with key access, boxed nothing at `e` by a
/// held valid body, and named in no left-out record at `e`. None at an epoch of a derived role, which boxes no holder.
///
/// Invariant: `e` covers no departure below such a holder that this node knows of, so the walk
/// judges `e` as boxing it at each of its held keysets (`super::walk_from`): a node told of no
/// departure re-seals it at an older one, which the departed party opens, so a node knowing one
/// writes nothing under `e`. A rotation leaving such a holder out records it (`left_out`), so
/// one that cannot box it (no write of its tenure taken in, ForkGrant `KeyHolder`) blocks nothing. Who
/// writes the inputs: boxes and records by `a`'s
/// writers; the holders by the walk. A box or record that does not reach this node only blocks
/// more.
pub(crate) fn unrecorded_out(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Vec<Tid>> {
    if super::role_boxed(tx.core, a, r).is_none() {
        return Ok(Vec::new());
    }
    // the boxes of the state, as Stale reads them
    let boxed: BTreeSet<Tid> = boxed_keysets(tx, a, r, e)?.into_iter().map(|x| x.0).collect();
    let out: Vec<Tid> = tx.core.key_holders(a).into_iter().filter(|(m, role)| *role >= r && !m.is_public() && !boxed.contains(m)).map(|x| x.0).collect();
    if out.is_empty() {
        return Ok(out);
    }
    let recs = records_at(tx, a, r, e)?;
    Ok(out.into_iter().filter(|m| keyed(tx.core, a, m) && !recs.contains_key(m)).collect())
}

/// The left-out records at `a`'s epoch `e` of role `r` (spec/keys.md §12, Left out) taken in
/// here: per holder, the keysets of it recorded and their causes, from `e`'s keyset (taken in
/// wherever `e` is established, `set_waiting`) and from the grants recording at `e` (`keys.0`
/// `out`, in `a`'s state) whose causes are held (`record_taken`; one not taken in
/// holds back its grant, `seal_role`), a keyset recorded more than once taking the
/// union of its causes. So a rotation copies only records taken in.
pub(crate) fn records_at(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<BTreeMap<Tid, BTreeMap<Epoch, BTreeSet<CommitId>>>> {
    let mut out: BTreeMap<Tid, BTreeMap<Epoch, BTreeSet<CommitId>>> = tx.core.ix.keysets.get(&(*a, r, *e)).map(|x| x.left_out.clone()).unwrap_or_default();
    let grants = tx.state(a, &crate::flows::ak("keys.0")?)?.map(crate::apply::keys::out_records).unwrap_or_default();
    for (k, xs) in grants {
        if k.role != r || osis_keys::aspects::from_schema(&k.epoch).ok() != Some(*e) {
            continue;
        }
        let at = out.entry(k.holder.0).or_default();
        for (q, c) in xs.into_iter().filter(|(_, c)| record_taken(tx.core, c)) {
            at.entry(q).or_default().extend(c);
        }
    }
    out.retain(|_, xs| !xs.is_empty());
    Ok(out)
}

/// Whether a left-out record with causes `causes` is taken in here (spec/keys.md §12 Left out):
/// every cause held (`Core::cause_held`).
fn record_taken(core: &Core, causes: &BTreeSet<CommitId>) -> bool {
    causes.iter().all(|c| core.cause_held(c))
}

/// The holders `a`'s epoch `e` of role `r` boxes, each with the keysets its box names (one,
/// or several jointly), by the boxes of `a`'s `secrets.0` state: every reader box counting at a
/// key among them (spec/keys.md §4 Reader boxes).
pub(crate) fn boxed_keysets(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Vec<(Tid, Vec<Epoch>)>> {
    let s = secrets_in(tx, a)?;
    let at = |k: &osis_schema::core_types::BoxKey| k.role == r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e);
    let mut out: Vec<(Tid, Vec<Epoch>)> = s.boxes.iter().filter(|(k, _)| at(k)).map(|(k, b)| (k.holder.0, osis_keys::box_keysets(b))).collect();
    out.extend(reader_keysets(tx, a, r, e)?);
    out.sort();
    out.dedup();
    Ok(out)
}

/// `boxed_keysets` of the reader boxes counting at `a`'s epoch `e` of role `r`.
fn reader_keysets(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Vec<(Tid, Vec<Epoch>)>> {
    let readers = crate::flows::readers_counted(tx, a)?;
    let at = |k: &osis_schema::core_types::BoxKey| k.role == r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e);
    Ok(readers.iter().filter(|(k, _)| at(k)).flat_map(|(k, bs)| bs.iter().map(move |b| (k.holder.0, osis_keys::box_keysets(b)))).collect())
}

/// The keysets the boxes put later at `a`'s epoch `e` of role `r` name (spec/keys.md §5 Stale): the
/// state's boxes written by a commit other than `e`'s rotation commit (`Indexes::boxed`, by
/// writing commit), and every reader box counting there.
fn late_keysets(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<BTreeSet<(Tid, Epoch)>> {
    let core = &*tx.core;
    let rot = core.ix.keysets.get(&(*a, r, *e)).map(|v| v.by.clone()).unwrap_or_default();
    let mut out: BTreeSet<(Tid, Epoch)> = core.boxed_at(a, r, e).filter(|(c, _)| !rot.contains(c)).flat_map(|(_, s)| s.keysets.iter().flat_map(|(m, ks)| ks.iter().map(move |k| (*m, *k)))).collect();
    out.extend(reader_keysets(tx, a, r, e)?.into_iter().flat_map(|(m, ks)| ks.into_iter().map(move |k| (m, k))));
    Ok(out)
}

/// The box clauses of `a`'s epoch `e` of role `r` (spec/keys.md §11, Encrypting under), with
/// their causes (Left out), `None` when none holds: a stale box (rule 2), a box of `a`'s
/// `secrets.0` state to a holder at `e` or, for a frozen epoch, the box to the mint admin at its epoch of
/// it (`EpochInfo::frozen_base`), naming a keyset of it held invalid, tainted, or listed by a
/// held valid keyset of it, or, for a box put later (`late_keysets`), one not arrived
/// (`unarrived`) or naming a fork lowering `e` does not (`late_stale`); or a box so naming a
/// keyset `a` leaves its holder out at (`left_out_at`). The causes: each listing keyset's
/// rotation commit, the invalid rotation commits of a keyset held invalid, the commits writing
/// a keyset not arrived, the fork lowerings `e` does not name, each keyless grant behind a
/// taint, each left-out record's causes.
pub(crate) fn box_blocked(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Option<BTreeSet<CommitId>>> {
    let mut named: Vec<(Tid, Epoch)> = boxed_keysets(tx, a, r, e)?.into_iter().flat_map(|(m, ks)| ks.into_iter().map(move |k| (m, k))).collect();
    // a frozen epoch is boxed to the mint admin at its epoch of it, whatever its box there names
    // (spec/keys.md §3 Derived epochs, Freezing): an unkeyed one has no box at all
    if let Some(m) = tx.core.mint_admin(a)
        && let Some(k) = tx.core.epochs(a).and_then(|v| v.role(r).get(e).and_then(osis_keys::EpochInfo::frozen_base))
    {
        named.push((m, k));
    }
    named.sort();
    named.dedup();
    let late = late_keysets(tx, a, r, e)?;
    let (mut hit, mut causes) = (false, BTreeSet::new());
    for (m, k) in named {
        if let Some(c) = box_stale(tx, a, r, e, &m, &k, late.contains(&(m, k)))? {
            hit = true;
            causes.extend(c);
        }
    }
    Ok(hit.then_some(causes))
}

/// Whether a box at `a`'s epoch `e` of role `r` to `m` naming `m`'s epoch `k` blocks `e`
/// (`box_blocked`), put later (`late`) or not, with its causes.
pub(crate) fn box_stale(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch, m: &Tid, k: &Epoch, late: bool) -> Result<Option<BTreeSet<CommitId>>> {
    let (mut hit, mut causes) = (false, BTreeSet::new());
    let held = keysets_of(tx, m, r, Some(k))?;
    let tainted = tainted(tx, m, r)?;
    if let Some(c) = stale_unwritten(tx.core, m, r, k, &held) {
        hit = true;
        causes.extend(c);
    } else if osis_keys::stale(k, &held, &tainted) {
        hit = true;
        for (j, _) in held.valid.iter().filter(|(_, l)| l.contains(k)) {
            causes.extend(keyset_commit(tx.core, m, r, j));
        }
        if held.invalid.contains(k) {
            causes.extend(invalid_writers(tx.core, m, r, k));
        }
        if tainted.contains(k) {
            causes.extend(keyless_causes(tx.core, m));
        }
    }
    if late {
        if let Some(c) = unarrived(tx.core, m, r, k) {
            hit = true;
            causes.extend(c);
        }
        let c = late_stale(tx.core, a, r, e, m, k);
        if !c.is_empty() {
            hit = true;
            causes.extend(c);
        }
    }
    if let Some(c) = left_out_at(tx, a, m, r)?.get(k) {
        hit = true;
        causes.extend(c.iter().copied());
    }
    Ok(hit.then_some(causes))
}

/// Stale by supersession alone (spec/keys.md §5 Stale): a box naming epoch `k` of `m` that no
/// held keyset writes (a derived epoch: none is written for it) is stale where this node holds
/// `k` superseded, as its keysets cannot say; with the causes, the rotation commits superseding
/// it, up the record chain where it moved with its mint admin's epoch. `None` where not.
///
/// Invariant: a departure from `m`'s mint admin G covered by G's rotation moves `m`'s derived
/// epoch, so a box to `m` at the old one, which the departed party derives, blocks its epoch
/// once that rotation is held here. Who writes the inputs: `m`'s and G's rotators (their
/// keysets and history boxes, judged as any).
fn stale_unwritten(core: &Core, m: &Tid, r: Role, k: &Epoch, held: &Keysets) -> Option<BTreeSet<CommitId>> {
    if held.valid.contains_key(k) || held.invalid.contains(k) {
        return None;
    }
    let (mut causes, mut at) = (BTreeSet::new(), Some((*m, *k)));
    let mut hit = false;
    while let Some((x, e)) = at.take() {
        let view = core.epochs(&x)?;
        let role = view.role(r);
        if !role.superseded(&e) {
            break;
        }
        hit = true;
        let by: Vec<Epoch> = role.epochs().filter(|(_, i)| i.established.is_some() && i.superseded_epochs().contains(&e)).map(|(j, _)| *j).collect();
        causes.extend(by.iter().filter_map(|j| keyset_commit(core, &x, r, j)));
        at = role.get(&e).and_then(|i| i.derived).zip(core.mint_admin(&x)).map(|(d, g)| (g, d));
    }
    hit.then_some(causes)
}

/// Whether `a`'s epoch `e` of role `r` boxes a holder past its key access to `a`, by a box of
/// its `secrets.0` state (spec/keys.md §13 Before encrypting, knowing re-key: a node that may rotate `a` re-keys while a
/// current epoch does), with the causes (Left out: the keyless grants' grant writes); `None`
/// when it does not.
pub(crate) fn keyless_at(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Option<BTreeSet<CommitId>>> {
    Ok(tainted(tx, a, r)?.contains(e).then(|| keyless_causes(tx.core, a)))
}

/// The grant writes of the keyless grants on `a` (spec/keys.md §12, Left out: a taint's or a box
/// past key access's cause), each as the write that began its tenure.
fn keyless_causes(core: &Core, a: &Tid) -> BTreeSet<CommitId> {
    let mut out = BTreeSet::new();
    let Some(on) = core.timelines().on(a) else { return out };
    for (h, p) in on.tenure_since() {
        if key_access(core).contains(&(*a, h)) {
            out.extend(p.map(|p| p.commit));
        }
    }
    out
}
