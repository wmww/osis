//! Departures from a thing (spec/keys.md §13 Rotation duties, spec/keys.md §10 Departures and covering): the ones this node
//! knows of, read from the role timeline (each holder's grant on the thing as this node holds
//! it, `GrantLog`: a holder holding less now than its grant gave it) and from the `secrets.0`
//! state (box holders at a current epoch that hold less than that role now), and the rotators of
//! current epochs that hold less than that role now by any path with key access; the names rotations write
//! (`names`), read from the same grants. A departure from a holder of `a` is none of `a`'s
//! (spec/keys.md §12), but a rotator whose role ran through one holds the epoch
//! it made: its lowering departs `a`. Departures are recomputed on demand (O(grant history)) and
//! cached per thing (`departures`), never stored. Keys read no clock: a grant counts by its role
//! with its `until` disregarded (`key_role`), so a grant past its `until` departs only by its
//! removal (a finalize, spec/permissions.md §2.3).

use crate::engine::State;
use crate::engine::{Core, On, Tx};
use crate::error::Result;
use crate::flows::secrets_in;
use osis_base::{Role, Tid};
use osis_keys::{Departure, GrantLog, GrantWrite};
use osis_perm::{At, GrantOp, RoleCommit, Timeline, WriteId};
use std::collections::{BTreeMap, BTreeSet};

/// The departure of a holder now holding `cur` from a role above it: from the role just above.
fn above_role(cur: Option<Role>) -> Option<Role> {
    match cur {
        None => Some(Role::Sync),
        Some(Role::Sync) => Some(Role::Read),
        Some(Role::Read) => Some(Role::Write),
        Some(Role::Write) => Some(Role::Admin),
        Some(Role::Admin) => None,
    }
}

/// The applied writes on grants on `t` in its timeline `tl`, each with its commit.
fn grant_writes<'t>(tl: &'t Timeline, t: &'t Tid) -> impl Iterator<Item = (&'t RoleCommit, &'t GrantOp)> + 't {
    tl.applied_on(t)
}

/// The role a grant value gives for keys (spec/keys.md §2 Holders for keys): its role, its `until`
/// disregarded; none for a removal's value saying retain (`until` 0, spec/permissions.md §2.2).
pub(crate) fn key_role(e: Option<&osis_perm::Grant>) -> Option<Role> {
    e.filter(|e| !e.says_retain()).map(|e| e.role)
}

/// The departure grant write `op` of `mc` on `t` makes, if it lowers the holder's grant for keys
/// (`key_role`): none for a key's grant, which holds nothing sealed (spec/permissions.md §1.2).
fn departure_of(tl: &Timeline, t: &Tid, mc: &RoleCommit, op: &GrantOp) -> Option<Departure> {
    let holder = op.holder.thing()?;
    let old = key_role(tl.edges_at(Some(mc.point())).get(&holder, t));
    Departure::of_change(holder, old, key_role(op.grant.as_ref()))
}

/// The key (spec/validity.md §1.2 Order) of point `p`.
fn key_of(p: &osis_perm::Point) -> osis_keys::Key {
    osis_keys::Key { ts: p.ts.to_u64(), node: p.node, commit: p.commit }
}

/// Each holder's grant on `a` as this node holds it (spec/keys.md §6, Grant writes): the held
/// writes on it whose commits are resolved (one that is not applies nothing until it is, like
/// one not held), in key order, each applied or not; applying nothing, whether it would over
/// the grant the newest applied write before it giving more set (`Timeline::applies_over`: a
/// second finalize of a removed grant), whether it would over the start or the grant any
/// applied write before it set (it fits), and whether its author held write on `a` just before
/// its point (`At::before`, as its authority is judged there: an author removed since still
/// counts); its start is the grant before the first of them (the record grant). Only commits this
/// node holds: names are met by holding them. The timeline is read whole only for a write
/// applying nothing (its verdicts over other grants and its author's role are judged there).
pub(crate) fn grant_logs<'t>(core: &crate::engine::State, on: &On<'t>, a: &Tid) -> BTreeMap<Tid, GrantLog> {
    let mut by: BTreeMap<Tid, Vec<(osis_perm::Point, WriteId, &'t RoleCommit, &'t GrantOp)>> = BTreeMap::new();
    for (w, mc, op) in on.held() {
        let Some(holder) = op.holder.thing() else { continue };
        if holder == *a || !core.ix.commits.contains_key(&mc.id) || core.ix.unresolved.contains(&mc.id) {
            continue;
        }
        by.entry(holder).or_default().push((mc.point(), w, mc, op));
    }
    by.into_iter()
        .map(|(m, mut ws)| {
            ws.sort_by_key(|x| x.0);
            let first = ws.first().map(|x| x.0);
            let start_grant = first.and_then(|p| on.grant_at(&m, Some(p)));
            // the applied writes so far, each with the grant it set
            let mut set: Vec<Option<osis_perm::Grant>> = Vec::new();
            let mut writes = Vec::new();
            for (p, w, mc, op) in ws {
                let role = key_role(op.grant.as_ref());
                let applied = on.is_applied(&w);
                let (takes, fits, counts) = if applied {
                    set.push(op.grant);
                    (true, true, false)
                } else {
                    let tl = on.whole();
                    let over = set.iter().rev().copied().find(|e| key_role(e.as_ref()) > role).unwrap_or(start_grant);
                    let takes = role < Some(Role::Admin) && tl.applies_over(&w, over);
                    let mut grants: Vec<Option<osis_perm::Grant>> = Vec::new();
                    for e in std::iter::once(start_grant).chain(set.iter().copied()) {
                        if !grants.contains(&e) {
                            grants.push(e);
                        }
                    }
                    let fits = takes || grants.into_iter().any(|e| tl.applies_over(&w, e));
                    (takes, fits, tl.role(&mc.author, a, At::before(p)) >= Some(Role::Write))
                };
                writes.push(GrantWrite { key: key_of(&p), role, applied, takes, fits, counts });
            }
            (m, GrantLog { start: key_role(start_grant.as_ref()), writes })
        })
        .collect()
}

/// The names a rotation of `a` writes (spec/keys.md §6 Names), from this node's own timeline of `a`:
/// per holder's grant (`grant_logs`), each applied write lowering it and each write applying
/// nothing that counts and gives a role (`GrantLog::names`). They are what an epoch covers
/// (`osis_keys::pins`), read from the same grants as the departures this node knows, so its own
/// epochs cover what it knows (else a rotator could never cover what it knows: a livelock).
/// `departs`: the rotation commit itself, when it departs a holder of `a` (it cannot name its own
/// ID).
pub(crate) fn names(core: &Core, a: &Tid, departs: Option<osis_keys::Own>) -> osis_keys::Names {
    let mut list = BTreeSet::new();
    if let Some(on) = core.timelines().on(a) {
        for (m, log) in grant_logs(core, &on, a) {
            list.extend(log.names(m));
        }
    }
    osis_keys::Names { list, departs }
}

/// The lowerings a rotation of `a` carries (spec/keys.md §5, Carried lowerings): the commits
/// of the explicit lowerings on `a` held here that took a party below write or admin there, its
/// own or through a thing below `a` at any depth (the walk records a lowering on everything the
/// lowered grant's target reaches), and that the party has not
/// regained. A reader's removal records none: it stays hidden from what holds `a`.
pub(crate) fn carried(core: &Core, a: &Tid) -> BTreeSet<osis_base::CommitId> {
    let Some(tl) = core.timelines().get(a) else { return BTreeSet::new() };
    let now = tl.roles_on(a, At::END);
    let on: BTreeSet<Tid> = now.keys().copied().chain([*a]).collect();
    carried_on(tl, a, &now, &on, |_| true)
}

/// The cuts (spec/validity.md §2.1) of the grants on each of `on` (`a` and what reaches it, its
/// roles there `now`) whose holder holds less on `a` at the end than the cut took, of the commits
/// `of` takes. A key holds on `a` what its grant on the cut's thing gives, capped by that thing's
/// role on `a`.
fn carried_on(tl: &Timeline, a: &Tid, now: &BTreeMap<Tid, Role>, on: &BTreeSet<Tid>, of: impl Fn(&osis_base::CommitId) -> bool) -> BTreeSet<osis_base::CommitId> {
    let mut out = BTreeSet::new();
    for t in on {
        for (w, mc, op) in tl.held_on(t) {
            if !of(&mc.id) {
                continue;
            }
            let Some(x) = tl.applied(&w) else { continue };
            let below = if x.cuts(Role::Write) { Role::Write } else if x.cuts(Role::Admin) { Role::Admin } else { continue };
            let holds = match op.holder {
                osis_base::Holder::Thing(h) => now.get(&h).copied(),
                osis_base::Holder::Key(k) => {
                    let via = if t == a { Some(Role::Admin) } else { now.get(t).copied() };
                    tl.key_grant(&k, t).map(|g| g.role).min(via)
                }
            };
            if holds < Some(below) {
                out.insert(mc.id);
            }
        }
    }
    out
}

/// The fork lowerings this node's reading applies that a rotation of `a` made here carries
/// (`carried`: on `a` and on the things below it; `Indexes::forks`, less what the reading
/// defeats): the rotation duty of a fork (notes/forks-principle.md, The rotation duty). Every
/// epoch of every role of `a` names each of them, or is blocked (`members::fork_unnamed`), so a
/// fork blocks on every side what boxes its thing (a key's removal, a lowering to a role depart
/// nothing) and every role of each thing whose rotations carry it: an honest epoch then names only
/// forks that block it, so each side's rotation supersedes on that side alone what came before,
/// which a store judging by each epoch's own side needs (model `ForkNamed`: `FN_nb_carry` fails
/// with the duty on `a`'s own lowerings alone). Empty while no fork is held.
///
/// Invariant (cost): a rotation of `a` here carries every commit this returns, so the duty is
/// met by one rotation per side per fork per thing carrying it; a party adding forks forces at
/// most one rotation of each such thing per fork lowering it signs that stands here. Who writes
/// the inputs: the fork's lowerings, by admins (a removed one's only as a backdated lowering, a
/// fork it starts), and this node's trust set.
pub(crate) fn fork_duty(core: &Core, a: &Tid) -> BTreeSet<osis_base::CommitId> {
    if core.ix.forks.is_empty() {
        return BTreeSet::new();
    }
    let mut out = carried(core, a);
    out.retain(|c| core.ix.forks.contains(c) && !core.ix.defeated.contains(c));
    out
}

/// Departures from `a` itself (spec/keys.md §10 Departures and covering): each holder whose grant (`grant_logs`) gave it
/// more than the grant holds it at now and than it holds now (`Core::key_holders`), shown by that
/// grant (a destroyed holder's grant stands, and its departure is its box's); and, shown by nothing (no
/// epoch covers them until a rotation supersedes the epoch), each holder with a box of the
/// `secrets.0` state at a current epoch of a role it holds less than now, and each rotator of a
/// current epoch holding less than its role now (`members::role_for_keys`: through holders
/// with key access). A grant departure concerns the roles above its current one up to the highest
/// it had; a box or rotator departure that role alone (an epoch of another role it neither made
/// nor holds a box at is no concern of it: counted, a link's sharer that left kept the link's
/// admin epoch, which nobody may rotate, uncovered, and so every role of the link and of what it
/// holds, for good).
fn direct_departures(tx: &mut Tx<'_>, a: &Tid) -> Result<BTreeSet<Departure>> {
    let current: BTreeMap<Tid, Role> = tx.core.key_holders(a).into_iter().collect();
    let mut out: BTreeSet<Departure> = grant_departures(tx, a)?.into_iter().collect();
    // per holder: each role a box or a made epoch had it hold that it holds less than now (that
    // role only: its other roles' epochs it neither made nor holds a box at)
    let mut left: BTreeSet<(Tid, Role)> = BTreeSet::new();
    let mut note = |m: Tid, cur: Option<Role>, r: Role| {
        if cur < Some(r) && m != *a {
            left.insert((m, r));
        }
    };
    if let Some(epochs) = tx.core.epochs(a) {
        // from the `secrets.0` state: a box at a current epoch of a role its holder no longer holds
        let s = secrets_in(tx, a)?;
        for k in s.boxes.keys() {
            if osis_keys::aspects::from_schema(&k.epoch).is_ok_and(|e| epochs.role(k.role).is_current(&e)) {
                note(k.holder.0, current.get(&k.holder.0).copied(), k.role);
            }
        }
        // the rotator of a current epoch holds its secret whatever the boxes say: one holding
        // less than that role now, for keys, by any path with key access (its role may have run
        // through a holder, whose departures are none of `a`'s; a keyless grant reads
        // nothing), departed it
        for r in osis_keys::ROLES {
            for e in epochs.role(r).current() {
                let Some(author) = tx.core.rotator(a, r, &e) else { continue };
                note(author, super::members::role_for_keys(tx.core, tx.core.timelines(), &author, a), r);
            }
        }
    }
    out.extend(left.into_iter().map(|(m, r)| Departure::holder(m, r).upto(r)));
    Ok(out)
}

/// The causes (spec/keys.md §12, Left out) of departure `d` from `x` that an epoch of role `r`
/// does not cover, `deps` the departures from `x` known: its newest grant write a covering epoch
/// must name (`Departure::newest_needed`), or, for a box or rotator departure no grant shows (no
/// epoch covers it), that of its holder's grant departure concerning `r` where there is one, else
/// the rotation commit of each current epoch of `r` its holder holds a box at or made.
///
/// Invariant: every departure has a cause, so every keyset it blocks is recorded. Who writes the
/// inputs: a grant write, by an admin of `x` (its departure ends with a regrant or its
/// invalidity, and the record with it); a rotation commit, by a writer of `x` (in force while
/// held: the box or made epoch shows the departed party holds the secret, which only a rotation
/// of `x` ends).
pub(crate) fn departure_causes(tx: &mut Tx<'_>, x: &Tid, r: Role, d: &Departure, deps: &[Departure]) -> Result<BTreeSet<osis_base::CommitId>> {
    let grant = std::iter::once(d).chain(deps.iter().filter(|e| e.holder == d.holder && e.grant.is_some() && e.concerns(r)));
    if let Some(k) = grant.filter_map(|e| e.newest_needed(r)).next() {
        return Ok(BTreeSet::from([k.commit]));
    }
    let s = secrets_in(tx, x)?;
    let Some(current) = tx.core.epochs(x).map(|ep| ep.role(r).current()) else { return Ok(BTreeSet::new()) };
    let boxed: BTreeSet<osis_crypto::Epoch> = s.boxes.keys().filter(|k| k.holder.0 == d.holder && k.role == r).filter_map(|k| osis_keys::aspects::from_schema(&k.epoch).ok()).collect();
    let mut out = BTreeSet::new();
    for e in current {
        let Some(c) = super::members::keyset_commit(tx.core, x, r, &e) else { continue };
        if boxed.contains(&e) || tx.core.ix.commits.get(&c).is_some_and(|m| m.view.author == d.holder) {
            out.insert(c);
        }
    }
    Ok(out)
}

/// Every departure `a`'s epochs must cover: its own (`direct_departures`). A memo
/// (`rotation::Memos::departures`).
pub(crate) fn departures(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<Departure>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.rotation.departures, a, |tx| Ok(direct_departures(tx, a)?.into_iter().collect()))
}

/// The grant departures of `departures`: each holder whose grant (`grant_logs`) gave it more
/// than the grant holds it at now and than it holds now. Read from grants alone, never boxes, so
/// a rule the boxes read (a left-out cause in force, `members::left_out_at`) may read it.
pub(crate) fn grant_departures(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<Departure>> {
    osis_base::memo::Memo::get_in(tx, |tx| &tx.core.rotation.grant_departures, a, |tx| {
        let current: BTreeMap<Tid, Role> = tx.core.key_holders(a).into_iter().collect();
        let mut out = Vec::new();
        if let Some(on) = tx.core.timelines().on(a) {
            for (m, log) in grant_logs(tx.core, &on, a) {
                // the greater of what the grant holds it at now and what it holds for keys now
                let from = above_role(current.get(&m).copied().max(log.now()));
                if let (Some(from), Some(upto)) = (from, log.most())
                    && from <= upto
                {
                    out.push(Departure::holder(m, from).upto(upto).grant(log));
                }
            }
        }
        Ok(out)
    })
}

/// The roles of `a` that `who` (its node thing, a link key it signs as, or a holder) may
/// rotate now (spec/keys.md §2, Who rotates): write and above rotates its role and below,
/// over grants with key access only (`members::key_skip`), each counted at most at the role it
/// is taken in for keys at (`members::caps_into`). A role through a keyless grant or a
/// destroyed thing is a role (a write by it is valid), but its holder never gets the secrets
/// of `a` it reaches through them, so holds none of `a`'s epochs to judge a rotation due by: it
/// leaves rotating to those that do (spec/keys.md §2, Key access, Closed). A rotation through a
/// grant beyond what is taken in for keys of it waits (spec/keys.md §9 Established), so its
/// holder rotates nothing through it.
///
/// The time is read up to the next `until` the answer turns at (`Clock::at`): a memo reading it
/// (a thing's epochs, `Core::record_grant_leaving`) holds until then, not moving at every tick.
pub fn may_rotate(core: &State, who: &Tid, a: &Tid) -> BTreeSet<Role> {
    // this node rotates nothing it holds pending on a fork (spec/validity.md §5.2 Pending)
    if core.is_own(who) && core.fork_pending(a) {
        return BTreeSet::new();
    }
    let skip = super::members::key_skip(core, core.timelines());
    let role = core.time.at(|now| {
        let ts = crate::flows::ts_at(now);
        let mut caps = super::members::caps_into(core, a, ts);
        caps.extend(skip.iter().map(|k| (*k, None)));
        // the role read back from `a` (`Timelines::role_now`): moved by the grants on what reaches it
        let (role, until) = match caps.is_empty() {
            true => core.timelines().role_now(who, a, ts),
            false => match core.timelines().get(a) {
                Some(tl) => {
                    let (roles, until) = tl.roles_capped(who, At::now(ts), &caps);
                    (roles.get(a).copied(), until)
                }
                None => (None, None),
            },
        };
        (role, until.map(|u| u.0))
    });
    osis_keys::ROLES.into_iter().filter(|r| role >= Some(Role::Write) && Some(*r) <= role).collect()
}

/// The known departures of `a`, each with the commit that made it when that is this node's
/// own self-removal (`own_leaving`): node-sync's cover check ignores such a departure until the
/// commit is logged (spec/keys.md §15 Lost access).
pub fn departures_with_own(tx: &mut Tx<'_>, a: &Tid) -> Result<Vec<(Departure, Option<osis_base::CommitId>)>> {
    Ok(departures(tx, a)?.into_iter().map(|d| { let c = own_leaving(tx.core, a, &d); (d, c) }).collect())
}

/// The commit of departure `d` from `a` when it is this node's own self-removal
/// (`own_removal_on`). From stored commits only, so a restart keeps it.
pub(super) fn own_leaving(core: &Core, a: &Tid, d: &Departure) -> Option<osis_base::CommitId> {
    own_removal_on(core, core.timelines().get(a)?, a, &d.holder)
}

/// The newest applied write on `holder`'s grant on `a` that changed its role for keys
/// (`key_role`), when it is this node's own self-removal (`own_leaving_write`). A later write
/// changing nothing (a sibling's concurrent removal of the same grant) leaves the removal it
/// follows the one behind the departure.
fn own_removal_on(core: &crate::engine::State, tl: &Timeline, a: &Tid, holder: &Tid) -> Option<osis_base::CommitId> {
    let changed = |mc: &RoleCommit, op: &GrantOp| key_role(tl.edges_at(Some(mc.point())).get(holder, a)) != key_role(op.grant.as_ref());
    let (mc, op) = grant_writes(tl, a).filter(|(mc, op)| op.holder == osis_base::Holder::Thing(*holder) && changed(mc, op)).max_by_key(|(mc, _)| mc.point())?;
    own_leaving_write(core, tl, a, mc, op).then_some(mc.id)
}

/// Whether applied write `op` of `mc` on `a`, the newest changing the holder's grant there, is this
/// node's own self-removal (spec/permissions.md §2.3, spec/keys.md §15 Own self-removal): it lowers the grant, it is a
/// self-removal, and it was made here, or by an own thing, or of a holder its own things
/// administer (the account), whichever node made it: it waits for it to be out.
fn own_leaving_write(core: &crate::engine::State, tl: &Timeline, a: &Tid, mc: &RoleCommit, op: &GrantOp) -> bool {
    let Some(h) = op.holder.thing() else { return false };
    let own = own_author(core, &mc.id, &mc.author) || administered(core, &h);
    own && departure_of(tl, a, mc, op).is_some() && crate::apply::validity::self_removal(core, &mc.author, a, &h, mc.ts)
}

/// Whether commit `c` signed as `author` is this node's: made here, or signed as an own thing.
fn own_author(core: &crate::engine::State, c: &osis_base::CommitId, author: &Tid) -> bool {
    core.ix.commits.get(c).is_some_and(|m| m.origin == crate::events::Origin::Local) || core.is_own(author)
}

/// Whether this node's own things administer `h` (its account): a self-removal of `h` is the
/// node's own, whichever of `h`'s nodes made it (spec/keys.md §15 Own self-removal).
fn administered(core: &crate::engine::State, h: &Tid) -> bool {
    core.is_own(h) || core.role_now(&core.tid(), h) == Some(Role::Admin)
}

/// Whether this node lost `a` by its own act alone: every own holder's grant reaching `a` (its own
/// things', or a holder they administer: its account; on `a` or, transitively, on a holder of a
/// grant on `a`) last changed by an own self-removal (`own_removal_on`). A path another ended
/// (a removal, a rotation leaving it out) makes the loss another's, though the node left
/// another path itself first (`lost_access`). O(the grant writes on `a` and the things
/// reaching it).
pub(crate) fn left_itself(core: &State, a: &Tid) -> bool {
    let mut seen = BTreeSet::new();
    let mut todo = vec![*a];
    let mut left = false;
    while let Some(x) = todo.pop() {
        if !seen.insert(x) {
            continue;
        }
        let Some(tl) = core.timelines().get(&x) else { continue };
        let holders: BTreeSet<Tid> = grant_writes(tl, &x).filter_map(|(_, op)| op.holder.thing()).collect();
        for h in holders {
            if !administered(core, &h) {
                todo.push(h);
            } else if own_removal_on(core, tl, &x, &h).is_some() {
                left = true;
            } else {
                return false;
            }
        }
    }
    left
}

/// Whether the newest write changing `holder`'s grant on `a` is an own self-removal sync waits
/// on (`own_removal_on`, `held_wait`).
pub(crate) fn own_leave_waits(core: &State, a: &Tid, holder: &Tid) -> bool {
    !core.ix.held_wait.is_empty() && core.timelines().get(a).and_then(|tl| own_removal_on(core, tl, a, holder)).is_some_and(|c| core.ix.held_wait.contains(&c))
}

/// Whether applied role commit `c` is an own self-removal (`own_removal_on`) on one of
/// `targets` (`waits::held::wait_if_own`).
pub(crate) fn own_self_removal(core: &Core, c: &osis_base::CommitId, targets: &BTreeSet<Tid>) -> bool {
    if !core.ix.commits.contains_key(c) {
        return false;
    }
    targets.iter().any(|t| core.timelines().get(t).is_some_and(|tl| grant_writes(tl, t).any(|(mc, op)| mc.id == *c && op.holder.thing().is_some_and(|h| own_removal_on(core, tl, t, &h) == Some(*c)))))
}
