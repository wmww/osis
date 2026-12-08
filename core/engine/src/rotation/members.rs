//! Holders as this node judges them (spec/keys.md §12): key access over the
//! grants for keys it holds (cached), a holder's held keysets, the recipient a box seals it
//! to, stale and keyless boxes of a thing, and the lowerings its keysets carry. The rules are
//! osis-keys' (`osis_keys::members`); this gathers their inputs.
//! A departure from a holder counts only as what this node may encrypt under
//! (`super::blocking`): sealing at a keyset is encrypting under it, and a joint box is held back
//! by departures only where every keyset it names misses one.

use crate::engine::{Core, Tx};
use crate::error::Result;
use crate::flows::secrets_in;
use osis_base::{CommitId, Role, Tid};
use osis_crypto::Epoch;
use osis_keys::{Grant, HolderKeys, Keysets, ROLES, Recipient, Seal};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The order of a grant for keys (spec/keys.md §2, key access): a grant by the write that began
/// its standing (`None`: a record grant, since before every change, so never the one left
/// keyless), then a grant being written now.
type Order = (u8, Option<osis_perm::Point>);

/// The grants for keys this node holds (spec/keys.md §2, key access): each holder's standing
/// on each thing with a timeline (`Timeline::standing_since`, record grants included), and the
/// record grant of each of `also` without a timeline here (nothing wrote it: in force).
fn grants(core: &Core, also: &[Tid]) -> Vec<osis_keys::Grant<Order>> {
    let mut grants = Vec::new();
    for t in &core.timelines().things() {
        let Some(on) = core.timelines().on(t) else { continue };
        for (h, since) in on.standing_since() {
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
pub(crate) fn key_access(core: &Core) -> Arc<BTreeSet<(Tid, Tid)>> {
    core.timelines().keyless()
}

/// The keyless grants among the grants for keys of one component's timeline `tl`: each holder's
/// standing on each thing (`Timeline::standing_since_all`, record grants included), as
/// `grants` gathers them. A keyless grant closes a cycle of grants (`osis_keys::key_access`),
/// and a cycle lies in one component, so the union over components is the answer over all; a
/// grant on a thing holding none is on no cycle, so only those on holders are judged
/// (`Timeline::standing_on_holders`): a thing minted and shared with nobody costs nothing here.
pub(crate) fn keyless_in(tl: &osis_perm::Timeline) -> BTreeSet<(Tid, Tid)> {
    let standing = tl.standing_on_holders(None);
    // counted: tests read that making a thing judges no component's grants anew
    osis_base::costs::count("keys: grants judged for key access", standing.values().map(|on| on.len() as u64).sum());
    keyless_among(standing)
}

/// Whether `h`'s grant on `a`, ended by the removal at `p`, had key access just before it: it
/// stood then and was no keyless grant among the grants for keys standing over the writes before
/// `p` (`keyless_in`'s rule there; spec/keys.md §16 Retain). Invariant: it reads only
/// applied, permission-checked writes and `p`, the removal's own point, so a writer choosing `p`
/// gets the answer an honest removal written there would have.
pub(crate) fn keyed_before(tl: &osis_perm::Timeline, a: &Tid, h: &Tid, p: osis_perm::Point) -> bool {
    let standing = tl.standing_since_all(Some(p));
    standing.get(a).is_some_and(|on| on.contains_key(h)) && !keyless_among(standing).contains(&(*a, *h))
}

/// `keyless_in` over the writes before `p` alone: the keyless grants as they stood there.
#[cfg(test)]
pub(crate) fn keyless_before(tl: &osis_perm::Timeline, p: osis_perm::Point) -> BTreeSet<(Tid, Tid)> {
    keyless_among(tl.standing_on_holders(Some(p)))
}

/// The keyless grants among the grants for keys `standing` (per thing, each holder's standing since).
fn keyless_among(standing: BTreeMap<Tid, BTreeMap<Tid, Option<osis_perm::Point>>>) -> BTreeSet<(Tid, Tid)> {
    let mut grants = Vec::new();
    for (t, on) in standing {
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
pub(crate) fn role_for_keys(core: &Core, who: &Tid, a: &Tid) -> Option<Role> {
    core.timelines().roles_on(a, osis_perm::At::KEYS, &key_skip(core)).get(who).copied()
}

/// The grants for keys (target, holder) a role for keys does not pass through: the keyless ones
/// (`key_access`) and those a destroyed thing holds (spec/keys.md §2, Holds; Closed). The
/// keyless set itself where nothing destroyed is named as a holder.
pub(crate) fn key_skip(core: &Core) -> Arc<BTreeSet<(Tid, Tid)>> {
    let keyless = key_access(core);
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
/// standing grant on `target` (`grant_holders`) keeps its standing's judgement, a new one comes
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

/// The held keysets of role `r` of thing `m` (spec/keys.md §5 Holders' keysets): the valid ones from `keysets`
/// (a foreign one among them: its list keeps what it lists stale, Foreign), and `k`, when it is
/// none of those, if held invalid.
pub(crate) fn keysets_of(tx: &mut Tx<'_>, m: &Tid, r: Role, k: Option<&Epoch>) -> Result<Keysets> {
    let mut out = Keysets::default();
    for (_, e, x) in tx.core.keysets_of(m).filter(|x| x.0 == r) {
        out.valid.insert(e, x.lists.clone());
    }
    if let Some(k) = k.filter(|k| !out.valid.contains_key(k))
        && tx.core.keyset_invalid(m, r, k)
    {
        out.invalid.insert(*k);
    }
    Ok(out)
}

/// The invalid commits whose `keys.0` body of `m` writes `k` as its keyset of `r`, where `k` is
/// held invalid (`Core::keyset_invalid`): a stale box's causes (Left out).
fn invalid_writers(core: &Core, m: &Tid, r: Role, k: &Epoch) -> BTreeSet<CommitId> {
    match core.keyset_invalid(m, r, k) {
        true => core.ix.keysets_invalid.get(&(*m, r, *k)).cloned().unwrap_or_default(),
        false => BTreeSet::new(),
    }
}

/// Foreign keysets (spec/validity.md §5.4 Foreign): a held valid keyset k of role r of
/// thing x is foreign when its box records (`Indexes::sealed`: written by a commit writing
/// k's keyset) name a keyset held invalid or foreign here. So k is foreign when the own records,
/// followed through held valid keysets, reach one held invalid: memoized per keyset
/// (`Core::foreign_of`).
///
/// Invariant: a foreign epoch rests on a write the node's side does not apply (one side per
/// party, notes/disputes.md Rotations under a fork), so it supersedes nothing here and makes no
/// rotation due here (`RoleEpochs::set_foreign`, `rotation_due`); it is blocked here by the very
/// box that makes it foreign (a box naming a keyset held invalid is stale, `box_blocked`; one
/// naming a foreign keyset is blocked through the box walk at that keyset's own such box,
/// `blocked_epoch`), so nobody here encrypts under it; a rotation here carries it in its history
/// box and lists it nowhere (`osis_keys::rotate_leaving_out`). To what holds a role on x, a
/// foreign keyset's list keeps what it lists stale, so a party removed below a knowing keyset
/// made foreign by an honest race is kept out above it
/// (`a_box_naming_an_invalid_keyset_is_recorded_with_its_rotation`), but it anchors
/// nothing and is sealed to nowhere (`sealing_at`; a stale keyset Seal then gives is blocked,
/// `seal_blocked`): counted as any keyset there, or listed by rotations, a fork below x makes
/// each side's keysets of x stale above x at the other, which leaves x out and re-keys it in
/// turn for good (ForkDepth `FD_fork_builder`, `FD_fork_list`;
/// `fork_two_below_one_side_first_stops_rotating`). Who writes the inputs: a box record
/// is written by the writer of `x`'s rotation commit (a party on the other side of a fork on a
/// holder among them); a keyset is held invalid by this node's own walk (a removed party's
/// forgery, the other side's rotations, a keyset planted at some nodes only). A writer of `x`
/// may re-write any keyset of `x`, one this node made included, beside a record naming a keyset
/// held invalid here, making it foreign (spec/validity.md §5.4 Foreign reads any commit writing the
/// keyset): that costs a rotation, never a leak, as a foreign epoch only stops superseding, so what it listed stays current here and is
/// judged by the ordinary rules (an uncovered departure there is due as ever).
pub(crate) fn is_foreign(core: &Core, x: &Tid, r: Role, k: &Epoch) -> bool {
    core.foreign_of.get(&(*x, r, *k), || foreign_walk(core, x, r, k))
}

/// `is_foreign` computed: the box records from `k` on, walked to a keyset held invalid. A kept
/// answer of a keyset met stands for the walk from it (the same walk's answer, whatever loops),
/// so a chain of holders, each boxed at the one above, costs a step per keyset, not per chain.
fn foreign_walk(core: &Core, x: &Tid, r: Role, k: &Epoch) -> bool {
    if core.keyset(x, r, k).is_none() {
        return false;
    }
    let mut seen = BTreeSet::from([(*x, *k)]);
    let mut todo = vec![(*x, *k)];
    while let Some((y, j)) = todo.pop() {
        let Some(at) = core.ix.sealed.get(&(y, r, j)) else { continue };
        for (h, js) in &at.keysets {
            for i in js {
                if core.keyset_invalid(h, r, i) {
                    return true;
                }
                if core.keyset(h, r, i).is_none() || !seen.insert((*h, *i)) {
                    continue;
                }
                if core.foreign_of.held(&(*h, r, *i)).is_some() {
                    if is_foreign(core, h, r, i) {
                        return true;
                    }
                    continue;
                }
                todo.push((*h, *i));
            }
        }
    }
    false
}

/// Marks the foreign epochs of thing `a` in `view`, its epochs as this node holds them
/// (`RoleEpochs::set_foreign`): those whose held valid keyset is foreign (`is_foreign`).
pub(crate) fn set_foreign(core: &Core, a: &Tid, view: &mut osis_keys::ThingEpochs) {
    for r in ROLES {
        let found: Vec<Epoch> = view.role(r).epochs().map(|(e, _)| *e).filter(|e| is_foreign(core, a, r, e)).collect();
        for e in found {
            view.role_mut(r).set_foreign(&e);
        }
    }
}

/// Marks the epochs of thing `a` in `view` whose keyset is not taken in here
/// (`RoleEpochs::set_waiting`, spec/keys.md §9 Established and current): a body of it is noted,
/// but it is not held (`Core::keyset`: its lowerings and causes), a keyset of a holder its box
/// records name is not taken in (`Core::named_held`), or an epoch it lists waits.
///
/// Invariant: an epoch is established only with what its keyset names, so a node never takes in
/// a rotation that left a holder out or boxed it at a keyset it lacks while sealing that holder
/// at an older one, never reads a record void for want of its cause (LeftOut.tla `names`;
/// `LO_voidunheld` is the rule without the wait), and never seals a holder into an epoch whose
/// history hands on one it has not taken in (`tests_left_out::left_out_holds_plain`). The epoch waits
/// as a part does: supersedes nothing, so the records before it keep counting until it arrives
/// (its rotator holds all it names). Who writes the inputs: the keyset's writers; one naming what
/// never comes stalls only that epoch and those listing it, which its holders' rotations pass by
/// (a writer re-writing an honest keyset with such a name forces a rotation, as a re-write making
/// it foreign does).
pub(crate) fn set_waiting(core: &Core, a: &Tid, view: &mut osis_keys::ThingEpochs) {
    for r in ROLES {
        // ascending n: a keyset lists only epochs below its own, so each is judged after those
        let mut epochs: Vec<Epoch> = view.role(r).epochs().map(|(e, _)| *e).collect();
        epochs.sort_by_key(|e| (e.n(), *e));
        let mut found: BTreeSet<Epoch> = BTreeSet::new();
        for e in epochs {
            // and one listing an epoch that waits here: its history hands that epoch on
            let lists = core.ix.keysets.get(&(*a, r, e)).is_some_and(|v| v.lists.iter().any(|j| found.contains(j)));
            if lists || waiting(core, a, r, &e) {
                found.insert(e);
            }
        }
        for e in found {
            view.role_mut(r).set_waiting(&e);
        }
    }
}

/// Whether epoch `e` of role `r` of `a` waits for what its own keyset names (`set_waiting`).
fn waiting(core: &Core, a: &Tid, r: Role, e: &Epoch) -> bool {
    if !core.ix.keysets.contains_key(&(*a, r, *e)) {
        return false;
    }
    if core.keyset(a, r, e).is_none() {
        return true;
    }
    core.ix.sealed.get(&(*a, r, *e)).is_some_and(|s| s.keysets.iter().any(|(m, ks)| ks.iter().any(|k| !core.named_held(m, r, k))))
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
/// `a` (`records_at`: taken in, so every cause is held) records for `m` with a cause that stands
/// here (`stands`). Each is blocked by a box (`box_blocked`, `seal_blocked`), so Seal leaves `m`
/// out at it.
///
/// Invariant: a record is evidence, not a verdict. Its effect is re-derived here from the commits
/// it names, so a record whose every cause this node holds and judges void (a departure ended by
/// a regrant or its invalidity, a grant given key access) counts nothing; one standing on a
/// rotation commit keeps `m` out until `m` re-keys (`stands`). Who writes it: any writer of `a`, naming any
/// keyset and any commits; a false record counts only while a commit it names is a standing cause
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
            if stands(tx, c)? {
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

/// Whether left-out cause `c`, held here, stands (spec/keys.md §11, Left out at): a commit writing
/// a keyset (a rotation) while held, valid or not: valid, its keyset supersedes what it lists or
/// is an epoch a departed party holds; invalid, it is a keyset no box may name; any other while
/// one of its grant writes is a departure's that its holder still has here, other than this
/// node's own (`super::others`), or a grant still keyless here.
///
/// Invariant: a cause stops standing only where this node can show what it showed is gone. An
/// grant write's departure ends with a regrant or its invalidity, a keyless grant with key
/// access, each judged by this node's own walk over held commits; a commit writing a keyset as
/// well (a removal's own rotation) stands as a rotation, since a record does not say which of
/// its writes it was named for. A keyset proves its block by
/// existing: invalid, a reader lacking what invalidates it would find it valid, so validity
/// cannot end it either way; the record it keeps ends with `m`'s re-key (`rekey_due`). Who
/// writes it: anyone; a hostile record naming any held rotation counts as one naming a standing
/// departure does, one rotation of `m` per record.
fn stands(tx: &mut Tx<'_>, c: &CommitId) -> Result<bool> {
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

/// The commit that wrote keyset `e` of role `r` of `x` (a left-out cause, spec/keys.md §12 Sealing):
/// its rotation commit (`Indexes::epoch_intro`), else the earliest held valid body writing it (a
/// compaction snapshot's, `HeldKeyset::since`).
pub(crate) fn keyset_commit(core: &Core, x: &Tid, r: Role, e: &Epoch) -> Option<CommitId> {
    core.ix.epoch_intro.get(&(*x, r, *e)).map(|v| v.1).or_else(|| core.keyset(x, r, e).and_then(|k| k.since).map(|p| p.commit))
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
/// standing cause forces at most one rotation of `m` per rotator of `m`, after
/// which that keyset is no longer current; a hostile writer's end with its removal from `a`.
/// `m`'s keysets and `a`'s holders are read only where a record counts.
pub(crate) fn rekey_due(tx: &mut Tx<'_>, a: &Tid, m: &Tid, r: Role) -> Result<bool> {
    if !out_at_current(tx, a, m, r)? {
        return Ok(false);
    }
    Ok(tx.core.key_holders(a).into_iter().any(|(h, role)| h == *m && role >= r && keyed(tx.core, a, m)))
}

/// Whether `a` leaves `m` out of `r` at a current keyset of `m` (`left_out_at`): a held valid
/// one no other held valid keyset that is not foreign lists, and none this node's view of `m`
/// holds superseded (a foreign keyset is listed nowhere, superseded by the history box of the
/// rotation carrying it, so the re-key's rotator holds it superseded). Read by the re-key
/// (`rekey_due`) and by reader boxes (`readers::counted`); it reads no boxes.
pub(crate) fn out_at_current(tx: &mut Tx<'_>, a: &Tid, m: &Tid, r: Role) -> Result<bool> {
    let out = left_out_at(tx, a, m, r)?;
    if out.is_empty() {
        return Ok(false);
    }
    let held = keysets_of(tx, m, r, None)?;
    // a foreign keyset supersedes nothing (spec/validity.md §5.4 Foreign)
    let listing: Vec<&BTreeSet<Epoch>> = held.valid.iter().filter(|(k, _)| !is_foreign(tx.core, m, r, k)).map(|(_, l)| l).collect();
    // and none this node's view of `m` holds superseded: a foreign keyset is listed nowhere, its
    // supersession read from the history box of the rotation carrying it, at a node holding its
    // secret (spec/keys.md §1 Supersedes; the re-key's rotator does)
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
    let Some(role) = seal_role(tx, a, m, role)? else { return Ok(Sealed::Out) };
    sealed_granted(tx, who, a, m, role)
}

/// The role up to which this node seals holder `m` of `a`, holding `role` (spec/keys.md §2 Key
/// access, Standing for keys): `role`, but where `m`'s standing on `a` began with a grant write,
/// at most what the newest write of it taken in gives (`write_taken`: the boxes and left-out
/// records for `m` in its commit name only what is held here), none while no write of it is.
///
/// Invariant: nobody seals a holder on the strength of a grant write whose boxes name a keyset
/// it lacks, or whose record it cannot judge: a node holding such a grant seals no older keyset
/// of the holder in its place (spec/keys.md §12 Carried), as a node without the grant seals
/// nothing. The standing waits; it is no keyless grant and no departure (`keyed`, Holds read
/// every applied write), so the holder's boxes stand and nothing re-keys for it. Who writes the
/// inputs: the grant's writer, its boxes and records; a write naming what never comes caps the
/// holder at what the writes before it give, so a hostile writer's write takes away nothing an
/// earlier honest one gave.
pub(crate) fn seal_role(tx: &mut Tx<'_>, a: &Tid, m: &Tid, role: Role) -> Result<Option<Role>> {
    let caps = osis_base::memo::Memo::get_in(tx, |tx| &tx.core.seal_caps, a, |tx| seal_caps(tx, a))?;
    Ok(match caps.get(m) {
        Some(cap) => (*cap).min(Some(role)),
        None => Some(role),
    })
}

/// The holders of `a` this node seals below their role for keys (`seal_role`), each with what
/// the newest write of its standing taken in gives. A memo (`Core::seal_caps`).
fn seal_caps(tx: &mut Tx<'_>, a: &Tid) -> Result<BTreeMap<Tid, Option<Role>>> {
    let mut out = BTreeMap::new();
    let Some(on) = tx.core.timelines().on(a) else { return Ok(out) };
    let since: BTreeMap<Tid, osis_perm::Point> = on.standing_since().into_iter().filter_map(|(h, p)| Some((h, p?))).collect();
    let mut writes: BTreeMap<Tid, Vec<(osis_perm::Point, CommitId, Option<Role>)>> = BTreeMap::new();
    for (w, mc, op) in on.held() {
        let Some(h) = op.holder.thing() else { continue };
        if since.get(&h).is_some_and(|p| mc.point() >= *p) && on.is_applied(&w) {
            writes.entry(h).or_default().push((mc.point(), mc.id, super::departures::key_role(op.grant.as_ref())));
        }
    }
    for (h, mut ws) in writes {
        ws.sort();
        let (mut taken, mut capped) = (None, false);
        for (_, c, role) in ws {
            if write_taken(tx, &c, a, &h)? {
                (taken, capped) = (role, false);
            } else {
                capped = true;
            }
        }
        if capped || taken.is_none() {
            out.insert(h, taken);
        }
    }
    Ok(out)
}

/// Whether commit `c`'s grant write on holder `m` of `a` is taken in for keys here
/// (`seal_role`): each box to `m` its valid `secrets.0` part on `a` puts names keysets of `m`
/// taken in (`Core::named_held`), and each left-out record for `m` its valid `keys.0` part puts
/// is taken in (`record_taken`). A part not held names nothing here: a part with a box still in
/// the state is kept (its write is live), so one dropped boxes nobody any more.
fn write_taken(tx: &mut Tx<'_>, c: &CommitId, a: &Tid, m: &Tid) -> Result<bool> {
    let Some(meta) = tx.core.ix.commits.get(c).cloned() else { return Ok(true) };
    let held = |tx: &mut Tx<'_>, name: &str| -> Result<Option<osis_crdt::Fragment>> {
        let Some(ai) = meta.aspect(a, &crate::flows::ak(name)?).filter(|ai| meta.valid_at(*ai)) else { return Ok(None) };
        crate::apply::held_fragment(tx, c, ai)
    };
    if let Some(f) = held(tx, "secrets.0")?
        && !crate::apply::keys::secrets_write(&f).boxes.iter().filter(|(k, _)| k.holder.0 == *m).all(|(k, b)| osis_keys::box_keysets(b).iter().all(|e| tx.core.named_held(m, k.role, e)))
    {
        return Ok(false);
    }
    if let Some(f) = held(tx, "keys.0")?
        && !crate::apply::keys::out_records(&f).iter().filter(|(k, _)| k.holder.0 == *m).all(|(_, xs)| xs.values().all(|cz| record_taken(tx.core, cz)))
    {
        return Ok(false);
    }
    Ok(true)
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
        // a foreign keyset anchors nothing and is sealed to nowhere (spec/validity.md §5.4
        // Holders, Foreign): its list keeps what it lists stale all the same
        let foreign: BTreeSet<Epoch> = held.valid.keys().filter(|k| is_foreign(tx.core, m, r, k)).copied().collect();
        let anchors: BTreeSet<Epoch> = anchors(tx, a, m, r)?.difference(&foreign).copied().collect();
        // a candidate carries a KEM key or its secret is held here (spec/keys.md §12 Seal). A
        // candidate below a KEM-less one is stale: `m` is left out (blocked by a box), never
        // sealed where a party removed since may be
        let bare: BTreeSet<Epoch> = held.valid.keys().filter(|k| tx.core.keyset(m, r, k).is_none_or(|x| x.kem_in.is_none()) && own.as_ref().is_none_or(|e| !e.role(r).is_established(k) || e.role(r).secret(k).is_none())).copied().collect();
        let skip: BTreeSet<Epoch> = tainted(tx, m, r)?.union(&foreign).chain(&bare).copied().collect();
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
        // stale: Seal gives it only where the keyset listing it is foreign (no candidate)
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
/// current keyset of `m` (held valid, listed by no other) blocked at the rotator with the causes
/// its judgement read (`super::blocking`), and the keysets `a`'s current keysets of that role
/// record already with theirs, a keyset recorded twice taking the union, less those another of
/// them descends from (a holder left out across rotations records its frontier, not its
/// history).
///
/// Invariant: every block has a cause, and every record names only commits the rotator's own
/// judgement read, so at a node holding them they block what they blocked at the rotator, and
/// stop where that node can show what they showed is gone (`stands`).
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
        // current as `rekey_due` reads it: a foreign keyset a rotation carries is superseded
        // where this node holds that rotation's secret
        let view = tx.core.epochs(m);
        let current: Vec<Epoch> = held.valid.keys().filter(|q| !held.valid.values().any(|l| l.contains(q)) && !view.as_ref().is_some_and(|v| v.role(r).superseded(q))).copied().collect();
        for k in current {
            if let Some((_, causes)) = super::blocking(tx, who, m, r, &k, &deps, super::Walk::Encrypt)? {
                ks.entry(k).or_default().extend(causes);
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
/// held valid body, and
/// named in no left-out record at `e`. None at an epoch of a derived role, which boxes no holder.
///
/// Invariant: `e` covers no departure below such a holder that this node knows of, so the walk
/// judges `e` as boxing it at each of its held keysets (`super::walk_from`): a node told of no
/// departure re-seals it at an older one, which the departed party opens, so a node knowing one
/// writes nothing under `e`. Who writes the inputs: boxes and records by `a`'s writers; the
/// holders by the walk. A box or record that does not reach this node only blocks more.
pub(crate) fn unrecorded_out(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Vec<Tid>> {
    if super::role_boxed(tx.core, a, r).is_none() {
        return Ok(Vec::new());
    }
    // every box a held valid body put at `e`, as Stale reads them (a rotation foreign here removes
    // boxes at epochs it does not supersede here), and the open-form boxes of the state
    let mut boxed: BTreeSet<Tid> = boxed_keysets(tx, a, r, e)?.into_iter().map(|x| x.0).collect();
    boxed.extend(tx.core.ix.boxed.get(&(*a, r, *e)).into_iter().flat_map(|x| x.keysets.keys().copied()));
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
/// holds back its grant's standing, `seal_role`), a keyset recorded more than once taking the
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
    let readers = crate::flows::readers_counted(tx, a)?;
    let at = |k: &osis_schema::core_types::BoxKey| k.role == r && osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|x| x == *e);
    let mut out: Vec<(Tid, Vec<Epoch>)> = s.boxes.iter().filter(|(k, _)| at(k)).map(|(k, b)| (k.holder.0, osis_keys::box_keysets(b))).collect();
    out.extend(readers.iter().filter(|(k, _)| at(k)).flat_map(|(k, bs)| bs.iter().map(move |b| (k.holder.0, osis_keys::box_keysets(b)))));
    out.sort();
    out.dedup();
    Ok(out)
}

/// The box clauses of `a`'s epoch `e` of role `r` (spec/keys.md §11, Encrypting under), with
/// their causes (Left out), `None` when none holds: a stale box (rule 2), a box to a holder
/// that a held valid `secrets.0` body of `a` puts at `e` (`Indexes::boxed`: whatever later
/// bodies write at its key, so a rotation foreign here removing it hides nothing) or, for a
/// frozen epoch, the box to the mint admin at its epoch of it (`EpochInfo::frozen_base`), naming a
/// keyset of it held invalid, tainted, or listed by a held valid keyset of it; or a box so
/// naming a keyset `a` leaves its holder out at (`left_out_at`). The causes: each listing keyset's rotation commit, the invalid rotation
/// commits of a keyset held invalid, each keyless grant behind a taint, each left-out record's
/// causes.
pub(crate) fn box_blocked(tx: &mut Tx<'_>, a: &Tid, r: Role, e: &Epoch) -> Result<Option<BTreeSet<CommitId>>> {
    let mut named: Vec<(Tid, Epoch)> = boxed_keysets(tx, a, r, e)?.into_iter().flat_map(|(m, ks)| ks.into_iter().map(move |k| (m, k))).collect();
    named.extend(tx.core.ix.boxed.get(&(*a, r, *e)).into_iter().flat_map(|x| x.keysets.iter().flat_map(|(m, ks)| ks.iter().map(move |k| (*m, *k)))));
    // a frozen epoch is boxed to the mint admin at its epoch of it, whatever its box there names
    // (spec/keys.md §3 Derived epochs, Freezing): an unkeyed one has no box at all
    if let Some(m) = tx.core.mint_admin(a)
        && let Some(k) = tx.core.epochs(a).and_then(|v| v.role(r).get(e).and_then(osis_keys::EpochInfo::frozen_base))
    {
        named.push((m, k));
    }
    named.sort();
    named.dedup();
    let (mut hit, mut causes) = (false, BTreeSet::new());
    let mut outs: BTreeMap<Tid, BTreeMap<Epoch, BTreeSet<CommitId>>> = BTreeMap::new();
    for (m, k) in named {
        let held = keysets_of(tx, &m, r, Some(&k))?;
        let tainted = tainted(tx, &m, r)?;
        if let Some(c) = stale_unwritten(tx.core, &m, r, &k, &held) {
            hit = true;
            causes.extend(c);
        } else if osis_keys::stale(&k, &held, &tainted) {
            hit = true;
            for (j, _) in held.valid.iter().filter(|(_, l)| l.contains(&k)) {
                causes.extend(keyset_commit(tx.core, &m, r, j));
            }
            if held.invalid.contains(&k) {
                causes.extend(invalid_writers(tx.core, &m, r, &k));
            }
            if tainted.contains(&k) {
                causes.extend(keyless_causes(tx.core, &m));
            }
        }
        if let std::collections::btree_map::Entry::Vacant(v) = outs.entry(m) {
            v.insert(left_out_at(tx, a, &m, r)?);
        }
        if let Some(c) = outs.get(&m).and_then(|o| o.get(&k)) {
            hit = true;
            causes.extend(c.iter().copied());
        }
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
/// past key access's cause), each as the write that began its standing.
fn keyless_causes(core: &Core, a: &Tid) -> BTreeSet<CommitId> {
    let mut out = BTreeSet::new();
    let Some(on) = core.timelines().on(a) else { return out };
    for (h, p) in on.standing_since() {
        if key_access(core).contains(&(*a, h)) {
            out.extend(p.map(|p| p.commit));
        }
    }
    out
}

/// The held rotation commits of the keysets the boxes `w` writes to holders name, and those
/// the keysets `keys` writes record holders were left out at (spec/keys.md §12, Carried),
/// with the lowerings each of those carries (Carried lowerings), and the held causes those
/// keysets record (Left out): logged under `a`'s units with the commit carrying `w`.
pub(crate) fn carried(core: &Core, w: Option<&osis_keys::SecretsWrite>, keys: Option<&osis_keys::KeysWrite>) -> Vec<osis_base::CommitId> {
    let boxed = w.into_iter().flat_map(|w| w.boxes.iter()).flat_map(|(k, b)| osis_keys::box_keysets(b).into_iter().map(|e| (k.holder, k.role, e)));
    let out = keys.into_iter().flat_map(|k| k.keysets.iter()).flat_map(|(r, ks)| ks.left_out.iter().flat_map(move |(m, xs)| xs.keys().filter_map(move |x| Some((*m, *r, osis_keys::aspects::from_schema(x).ok()?)))));
    // and those a grant's left-out records name
    let granted = keys.into_iter().flat_map(|k| k.out.iter()).flat_map(|(b, xs)| xs.keys().map(move |x| (b.holder, b.role, *x)));
    // the causes the keysets and records record (Left out), each held
    let recs = keys.into_iter().flat_map(|k| k.keysets.values()).flat_map(|ks| ks.left_out.values().flat_map(|xs| xs.values().flatten().copied()));
    let causes: Vec<CommitId> = recs.chain(keys.into_iter().flat_map(|k| k.out.values()).flat_map(|xs| xs.values().flatten().copied())).filter(|c| core.cause_held(c)).collect();
    let mut out: Vec<osis_base::CommitId> = boxed
        .chain(out)
        .chain(granted)
        .flat_map(|(m, r, e)| {
            let carries = core.keyset(&m.0, r, &e).into_iter().flat_map(|x| x.lowerings.iter().copied());
            core.ix.epoch_intro.get(&(m.0, r, e)).map(|x| x.1).into_iter().chain(carries).collect::<Vec<_>>()
        })
        .chain(causes)
        .collect();
    out.sort();
    out.dedup();
    out
}
