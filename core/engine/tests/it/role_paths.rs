#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Role commits state real paths (notes/path-form.md, Role paths; spec/permissions.md §1.4 Path,
//! §2): each role commit the engine writes states the path by which its
//! author reaches what it writes, and the engine judges each grant write as a walk afresh over the
//! stated paths does (`walk_afresh`).

use crate::common;
use crate::flows::{grant_of, follow, people, spread, thing_of, actor_of};
use common::*;
use osis_base::{Role, Tid};
use osis_engine::flows::{Lowering, LinkSpec};
use osis_engine::local_peer::LocalPeer;
use osis_engine::Mutation;
use osis_perm::{At, Point};
use osis_schema::core_types as ct;
use std::collections::BTreeMap;

/// The representative world's peers (accounts `pa`..`pd`, written as their accounts) and things.
pub(crate) struct World {
    pub lp: LocalPeer,
}

/// Peer `by` grants `to` `e` on `t` (`LocalPeer::grant_through`: a holder thing refers to `t`).
fn grant(lp: &mut LocalPeer, by: usize, t: Tid, to: Tid, e: ct::Grant) {
    lp.grant_through(by, t, to, &e);
    lp.advance(1000);
    spread(lp);
}

fn remove(lp: &mut LocalPeer, by: usize, t: Tid, holder: Tid) {
    lp.peers[by].engine.lower(&t, &Lowering { holder, new: None, retain: None }).unwrap();
    lp.advance(1000);
    spread(lp);
}

fn may_grant(role: Role) -> ct::Grant {
    ct::Grant { may_grant: true, ..grant_of(role) }
}

/// Four accounts A (0), B (1), C (2), D (3). B grants through one holder (H1 on T1) and through
/// three (K1, K2, K3 on T3) and removes D through the three (the removal rotates T3); B, admin of
/// H5, takes H5 off T5 (a self-removal through a holder: B's only role there is through H5); C
/// leaves T1 itself; B adds D to T4 by H4's may-grant flag and C adds B by its own; a timed grant
/// on T1 ends and B finalizes it; C redeems a single-use link to T7; on T6, B grants D write and
/// writes content only C receives, A removes B (the grant falls), and C writes an addendum for the
/// content, then leaves T6 itself (an admin's leave); A removes
/// C from T8, which A reaches by a descent of two steps; last, A grants C and D read on T3 and
/// T5, so every node reads things whose paths run through holders.
/// Built once per process, a copy each call (notes/test-harnesses.md, Copied worlds).
pub(crate) fn world() -> World {
    World { lp: LocalPeer::cached("role_paths::world", || (built(), ())).0 }
}

fn built() -> LocalPeer {
    let (mut lp, ps) = people(4);
    let (pa, pb, pc, pd) = (ps[0], ps[1], ps[2], ps[3]);
    let mut things: Vec<Tid> = (0..13).map(|i| if i == 12 { actor_of(&mut lp, 0, pa) } else { thing_of(&mut lp, 0, pa) }).collect();
    let &[t1, h1, t3, k1, k2, k3, t5, h5, t4, h4, t6, t7, g8] = &things[..] else { unreachable!() };
    let t8 = thing_of(&mut lp, 0, g8);
    things.push(t8);
    spread(&mut lp);
    // through one holder
    grant(&mut lp, 0, t1, h1, grant_of(Role::Admin));
    grant(&mut lp, 0, h1, pb, grant_of(Role::Admin));
    grant(&mut lp, 1, t1, pc, grant_of(Role::Write));
    // through three, and a removal with its rotation
    grant(&mut lp, 0, t3, k3, grant_of(Role::Admin));
    grant(&mut lp, 0, k3, k2, grant_of(Role::Admin));
    grant(&mut lp, 0, k2, k1, grant_of(Role::Admin));
    grant(&mut lp, 0, k1, pb, grant_of(Role::Admin));
    grant(&mut lp, 1, t3, pd, grant_of(Role::Read));
    remove(&mut lp, 1, t3, pd);
    // a leave through a holder, and one by the holder itself
    grant(&mut lp, 0, t5, h5, grant_of(Role::Write));
    grant(&mut lp, 0, h5, pb, grant_of(Role::Admin));
    remove(&mut lp, 1, t5, h5);
    remove(&mut lp, 2, t1, pc);
    // may-grant grants: by a holder's flag and by one's own
    grant(&mut lp, 0, t4, h4, may_grant(Role::Write));
    grant(&mut lp, 0, h4, pb, may_grant(Role::Write));
    grant(&mut lp, 1, t4, pd, grant_of(Role::Read));
    grant(&mut lp, 0, t4, pc, may_grant(Role::Write));
    grant(&mut lp, 2, t4, pb, grant_of(Role::Read));
    // a finalize of an ended grant
    let until = osis_base::Time(lp.peers[0].engine.now().0 + 500);
    grant(&mut lp, 0, t1, pd, ct::Grant { until: Some(until), ..grant_of(Role::Read) });
    lp.advance(2000);
    lp.peers[1].engine.ensure_rotated(&t1).unwrap();
    spread(&mut lp);
    // a single-use link redemption
    let (link, _, _) = lp.peers[0].engine.create_link(&pa, &LinkSpec { target: t7, role: Role::Read, until: None, peers: Vec::new(), single_use: true }).unwrap();
    follow(&mut lp, &link);
    spread(&mut lp);
    lp.peers[2].engine.redeem(&link, &pc, true).unwrap();
    lp.advance(1000);
    spread(&mut lp);
    // an addendum for what A's removal of B left out, then C's own leave
    grant(&mut lp, 0, t6, pb, grant_of(Role::Admin));
    grant(&mut lp, 0, t6, pc, grant_of(Role::Admin));
    lp.peers[1].engine.grant(&t6, &pd, &grant_of(Role::Write)).unwrap();
    let mut m = Mutation::new();
    m.set(t6, &REG, &s("by b")).unwrap();
    lp.peers[1].engine.commit(m).unwrap();
    lp.sync(1, 2).unwrap();
    lp.advance(1000);
    remove(&mut lp, 0, t6, pb);
    spread(&mut lp);
    remove(&mut lp, 2, t6, pc);
    // a removal by a descent of two steps
    grant(&mut lp, 0, t8, pc, grant_of(Role::Admin));
    remove(&mut lp, 0, t8, pc);
    // C and D read T3 and T5: every node holds things whose evidence needs copies
    for t in [t3, t5] {
        for h in [pc, pd] {
            grant(&mut lp, 0, t, h, grant_of(Role::Read));
        }
    }
    lp
}

/// Whether `p` is on `q`'s record chain (above `q`).
fn above(e: &osis_engine::Engine, p: Tid, q: Tid) -> bool {
    std::iter::successors(e.core.created(&q).and_then(|r| r.mint_admin()), |y| e.core.created(y).and_then(|r| r.mint_admin())).take(70).any(|x| x == p)
}

/// The role and the may-grant role hop `p` to `q` gives just before `point`: admin for a descent, else `p`'s
/// direct grant on `q` (`None`: no grant held).
fn hop(e: &osis_engine::Engine, p: Tid, q: Tid, marked: bool, point: Point) -> Option<(Role, Option<Role>)> {
    // a hop marked direct reads the direct grant, and only off a descent of two steps or more
    if marked {
        assert!(above(e, p, q) && e.core.created(&q).and_then(|r| r.mint_admin()) != Some(p), "a mark off a descent of two steps: {p:?} {q:?}");
    } else if above(e, p, q) {
        return Some((Role::Admin, Some(Role::Admin)));
    }
    let tl = e.core.timelines().get(&q)?;
    let grants = tl.edges_at(Some(point));
    let x = grants.get(&p, &q).filter(|x| x.alive_at(Some(point.ts)))?;
    Some((x.role, if x.role == Role::Admin { Some(Role::Admin) } else { x.may_grant.then_some(x.role) }))
}

// spec/permissions.md §1.4 Path, §2.3 Self-removal and May-grant grant, spec/wire.md §4 field 2:
// every role commit states a real path. Over the representative world, each role commit A holds
// states one path, purge index 0, whose hops from its author to each thing it writes (to the
// holder, for a self-removal) are held grants or descents just before its key, giving what the
// commit needs there: the author's role on the thing (admin for an admin's grant write, its role
// for a rotation), admin up to the holder for a self-removal, the granted role as
// may-grant on the last grant for a may-grant grant. Every kind the table names is met.
#[test]
fn every_stated_role_path_is_a_chain_of_held_grants() {
    let w = world();
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lens: BTreeMap<usize, usize> = BTreeMap::new();
    for (i, id) in (0..4).flat_map(|i| w.lp.peers[i].engine.commit_ids().into_iter().map(move |id| (i, id))) {
        let e = &w.lp.peers[i].engine;
        let Some(h) = e.header(&id) else { continue };
        if !h.kind.is_role() {
            continue;
        }
        let osis_commit::Paths::One(p) = &h.path else { panic!("{id:?}: a role commit states one path") };
        assert_eq!(p.purge, 0, "{id:?}");
        let point = Point { ts: h.ts, node: h.author, commit: id };
        *lens.entry(p.things.len()).or_default() += 1;
        // judged where its things' records are held: each node checks what it reads
        if h.things().iter().any(|t| *t != h.author && e.core.created(t).is_none()) {
            continue;
        }
        for t in h.things() {
            let listed = p.to(&t).to_vec();
            let end = listed.last().copied().unwrap_or(h.author);
            let tl = e.core.timelines().get(&t);
            let ops: Vec<(osis_base::Holder, Option<osis_perm::Grant>)> = tl.map(|tl| tl.held_on(&t).filter(|(w, _, _)| w.0 == id).map(|(_, _, op)| (op.holder, op.grant)).collect()).unwrap_or_default();
            let leave = !ops.is_empty() && ops.iter().any(|(m, _)| *m == osis_base::Holder::Thing(end));
            // a thing signed as writing itself: [S] (spec/permissions.md §1.4 Path)
            let members: Vec<Tid> = std::iter::once(h.author).chain(listed.iter().copied()).chain((!leave && t != h.author).then_some(t)).collect();
            let hops: Vec<(Role, Option<Role>)> = members.windows(2).enumerate().map(|(j, x)| hop(e, x[0], x[1], p.direct >> j & 1 == 1, point).unwrap_or_else(|| panic!("{id:?}: {:?} holds nothing on {:?} (path to {t:?}: {listed:?}; {:?}, effective {:?}, record {:?})", x[0], x[1], h.aspects.iter().map(|a| (a.tid, a.ak.as_str().to_string())).collect::<Vec<_>>(), e.core.timelines().role(&h.author, &t, At::before(point)), e.core.created(&t)))).collect();
            let role = hops.iter().map(|x| x.0).min().unwrap_or(Role::Admin);
            let has = |ak: &str| h.aspects.iter().any(|a| a.tid == t && a.ak.as_str() == ak);
            let effective = e.core.timelines().role(&h.author, &t, At::before(point));
            if leave {
                assert_eq!(role, Role::Admin, "{id:?}: a self-removal's path gives admin up to its holder");
                *seen.entry(if listed.is_empty() { "leave" } else { "leave through a holder" }).or_default() += 1;
                if ops.len() == 2 {
                    *seen.entry("redemption").or_default() += 1;
                }
            } else if has("roles.0") && effective < Some(Role::Admin) && ops.iter().any(|(_, v)| v.is_some_and(|v| v.until.is_none())) {
                let granted = ops.iter().filter_map(|(_, v)| v.map(|v| v.role)).max().unwrap();
                let (last, rest) = hops.split_last().unwrap();
                assert!(rest.iter().all(|x| x.0 >= granted) && last.1 >= Some(granted), "{id:?}: a may-grant grant's path gives {granted:?} as may-grant: {hops:?}");
                *seen.entry("may-grant").or_default() += 1;
            } else {
                assert!(Some(role) >= effective, "{id:?}: the path gives {role:?}, the author's role there is {effective:?}");
                let kind = if has("roles.0") && h.frontier.is_none() && ops.iter().all(|(_, v)| v.is_none()) {
                    "finalize"
                } else if has("roles.0") {
                    "admin grant write"
                } else if has("keys.0") {
                    "rotation"
                } else {
                    "other"
                };
                *seen.entry(kind).or_default() += 1;
            }
        }
    }
    for k in ["leave", "leave through a holder", "redemption", "may-grant", "finalize", "admin grant write", "rotation"] {
        assert!(seen.contains_key(k), "no {k}: {seen:?}");
    }
    assert!(lens.contains_key(&1) && lens.contains_key(&3), "paths through one and three holders: {lens:?}");
    // the addendum: a content commit on T6 writing `addenda.0`, stating its real path
    let e = &w.lp.peers[0].engine;
    let addenda = e.commit_ids().into_iter().filter_map(|id| e.header(&id)).filter(|h| h.kind == osis_commit::Kind::Content && h.aspects.iter().any(|a| a.ak.as_str() == "addenda.0")).count();
    assert!(addenda >= 1, "an addendum is written");
}

/// A walk afresh (`osis_perm::paths::Paths::evaluate`, notes/perm-paths.md) over the role commits
/// engine `e` holds: each grant write a part along the path its commit states for its target (its
/// value and frontier as `e`'s timeline reads them); `e`'s trust set; records for every thing
/// named. With each part's ID in `e`'s timeline and its target.
pub(crate) fn walk_afresh(e: &osis_engine::Engine) -> (osis_perm::paths::Paths, BTreeMap<osis_perm::WriteId, (osis_perm::WriteId, Tid)>) {
    use osis_perm::paths::{Commit, GrantWrite, Part, PartKind};
    let mut commits = Vec::new();
    let mut ids = BTreeMap::new();
    let mut named: std::collections::BTreeSet<Tid> = std::collections::BTreeSet::new();
    let mut trust = std::collections::BTreeSet::new();
    for id in e.commit_ids() {
        let Some(h) = e.header(&id) else { continue };
        if h.kind != osis_commit::Kind::Role {
            continue;
        }
        let osis_commit::Paths::One(p) = &h.path else { panic!("a role commit states one path") };
        let mut parts = Vec::new();
        named.insert(h.author);
        named.extend(p.things.iter().copied());
        let things: std::collections::BTreeSet<Tid> = h.aspects.iter().map(|a| a.tid).collect();
        for t in things {
            named.insert(t);
            let path = p.to(&t).to_vec();
            if let Some(tl) = e.core.timelines().get(&t) {
                let mut ops: Vec<_> = tl.held_on(&t).filter(|(w, _, _)| w.0 == id).collect();
                ops.sort_by_key(|(_, _, op)| op.holder);
                for (w, c, op) in ops {
                    named.extend(op.holder.thing());
                    let nid = osis_perm::WriteId(id, parts.len() as u32);
                    if tl.trust().contains(&w) {
                        trust.insert(nid);
                    }
                    ids.insert(nid, (w, t));
                    let frontier = c.frontier.as_ref().map(|f| (**f).clone());
                    parts.push(Part { on: t, path: path.clone(), direct: p.direct, kind: PartKind::Grant(GrantWrite { holder: op.holder, value: op.grant, frontier }) });
                }
            }
        }
        if !parts.is_empty() {
            commits.push(Commit { id, ts: h.ts, author: h.author, key: e.core.created(&h.author).and_then(|r| r.key()).expect("a held commit's author's record"), parts });
        }
    }
    // every record up each named thing's chain, each record's holder
    let mut records = BTreeMap::new();
    let mut todo: Vec<Tid> = named.into_iter().collect();
    while let Some(t) = todo.pop() {
        if let Some(a) = e.core.created(&t).map(|r| r.holder())
            && records.insert(t, a).is_none()
            && let osis_base::Holder::Thing(a) = a
        {
            todo.push(a);
        }
    }
    (osis_perm::paths::Paths::evaluate(&records, trust, &commits), ids)
}

/// Where engine `e`'s timeline differs from `walk_afresh`: each grant write whose applied/not
/// differs, and each grant whose final role differs (every `until` counted removed).
pub(crate) fn differs_from_afresh(e: &osis_engine::Engine) -> Vec<String> {
    let (paths, ids) = walk_afresh(e);
    let mut out = Vec::new();
    for (nid, (w, t)) in &ids {
        let tl = e.core.timelines().get(t).unwrap();
        let old = tl.is_applied(w);
        let new = matches!(paths.status(nid), Some(osis_perm::paths::Status::Applied | osis_perm::paths::Status::MayGrant));
        if old != new {
            let (author, holder, _) = tl.grant_op(w).unwrap();
            out.push(format!("grant write {:?} by {author:?} on ({holder:?}, {t:?}): engine {old}, afresh {:?}", w.0, paths.status(nid)));
        }
    }
    let finals = paths.finals();
    let mut targets: std::collections::BTreeSet<Tid> = finals.keys().map(|k| k.1).collect();
    targets.extend(ids.values().map(|x| x.1));
    for t in targets {
        let Some(tl) = e.core.timelines().get(&t) else { continue };
        let grants = tl.edges_at(None);
        let old: BTreeMap<Tid, Role> = grants.holders(&t).filter(|(_, x)| x.until.is_none()).map(|(m, x)| (*m, x.role)).collect();
        let new: BTreeMap<Tid, Role> = finals.iter().filter(|(k, v)| k.1 == t && v.0.is_some()).filter_map(|(k, v)| Some((k.0.thing()?, v.0.unwrap()))).collect();
        if old != new {
            out.push(format!("roles on {t:?}: engine {old:?}, afresh {new:?}"));
        }
    }
    out
}

// spec/validity.md §1.6 (the role timeline is the settled walk): the engine's
// timeline, updated as commits came, gives every grant write the verdict and every grant the final
// role a walk afresh over the stated role paths gives, at every node of the representative world.
#[test]
fn the_engine_judges_stated_role_paths_as_a_walk_afresh_does() {
    let w = world();
    for i in 0..4 {
        assert_eq!(differs_from_afresh(&w.lp.peers[i].engine), Vec::<String>::new(), "peer {i}");
    }
}

/// The newest role commit at peer `i` writing `holder`'s grant on `t`: its header, and a walk
/// afresh's status of that grant write.
fn newest_write(lp: &LocalPeer, i: usize, t: Tid, holder: Tid) -> (std::sync::Arc<osis_commit::Header>, Option<osis_perm::paths::Status>) {
    let e = &lp.peers[i].engine;
    let tl = e.core.timelines().get(&t).unwrap();
    let (w, _, _) = tl.held_on(&t).filter(|(_, _, op)| op.holder == osis_base::Holder::Thing(holder)).max_by_key(|(_, c, _)| c.ts).unwrap();
    let (paths, ids) = walk_afresh(e);
    let nid = ids.iter().find(|(_, (x, _))| *x == w).map(|(n, _)| *n).unwrap();
    (e.header(&w.0).unwrap(), paths.status(&nid))
}

fn one_path(h: &osis_commit::Header) -> Vec<Tid> {
    let osis_commit::Paths::One(p) = &h.path else { panic!("one path") };
    p.things.clone()
}

// spec/permissions.md §1.4 Path, §2.3 Self-removal: B, admin of holder H, removes H from T, where
// B's only admin on T is through H: a self-removal (its path, [H], ends at the holder), carrying
// no frontier (roles-model `an_honest_holder_leave_is_no_dispute`: K makes A2 leave T1 by [A2]).
// With a direct admin grant of its own on T, the same removal is explicit: the empty path, a
// frontier, and B's own grant the last grant.
#[test]
fn removing_the_holder_one_acts_through_is_a_self_removal() {
    for direct in [false, true] {
        let (mut lp, ps) = people(2);
        let (pa, pb) = (ps[0], ps[1]);
        let t = thing_of(&mut lp, 0, pa);
        let h = thing_of(&mut lp, 0, pa);
        spread(&mut lp);
        grant(&mut lp, 0, t, h, grant_of(Role::Admin));
        grant(&mut lp, 0, h, pb, grant_of(Role::Admin));
        if direct {
            grant(&mut lp, 0, t, pb, grant_of(Role::Admin));
        }
        remove(&mut lp, 1, t, h);
        for i in 0..2 {
            let (hd, st) = newest_write(&lp, i, t, h);
            if direct {
                assert!(one_path(&hd).is_empty() && hd.frontier.is_some(), "peer {i}: {:?}", hd.path);
            } else {
                assert!(one_path(&hd) == [h] && hd.frontier.is_none(), "peer {i}: {:?}", hd.path);
            }
            assert_eq!(st, Some(osis_perm::paths::Status::Applied), "peer {i} direct {direct}");
            assert!(differs_from_afresh(&lp.peers[i].engine).is_empty(), "peer {i}: {:?}", differs_from_afresh(&lp.peers[i].engine));
            assert_eq!(lp.peers[i].engine.roster(&t).get(&h), None);
        }
    }
}

// spec/commits.md §2: a role commit changes at most one grant, a shape rule binding the writer
// alone; a receiver judges each grant write on its own. B, admin of T1 by its own grant and
// of T2 only through H, writes past the writer's rules one role commit granting C write on both.
// No one path serves both things, so it states the Interim one; it is written, and a receiver
// judges T1's grant write on its own. Fails where the writer asserts one path for every role
// commit, shape rules skipped or not.
#[test]
fn a_hostile_role_commit_on_things_reached_apart_is_written() {
    let (mut lp, ps) = people(3);
    let (pa, pb, pc) = (ps[0], ps[1], ps[2]);
    let t1 = thing_of(&mut lp, 0, pa);
    let t2 = thing_of(&mut lp, 0, pa);
    let h = thing_of(&mut lp, 0, pa);
    spread(&mut lp);
    grant(&mut lp, 0, t1, pb, grant_of(Role::Admin));
    grant(&mut lp, 0, t2, h, grant_of(Role::Admin));
    grant(&mut lp, 0, h, pb, grant_of(Role::Admin));
    let mut m = Mutation::new();
    for t in [t1, t2] {
        m.op(t, &ct::ROLES, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(osis_base::Value::Weak(pc))], op: osis_crdt::Op::Set(osis_schema::Codec::to_value(&grant_of(Role::Write))) }).unwrap();
    }
    lp.peers[1].engine.commit_hostile(m).unwrap().expect("the commit writes");
    lp.advance(1000);
    spread(&mut lp);
    assert_eq!(lp.peers[0].engine.roster(&t1).get(&pc).map(|e| e.role), Some(Role::Write));
}

// spec/permissions.md §2.3 May-grant grant ("a grant write whose path gives admin on T is
// explicit, whatever it sets"): B holds admin on T through H and a direct write grant with the
// may-grant flag; its grant of read to C states the admin path [H], not its own flag's (the empty
// path), and applies as an explicit grant, not a may-grant grant.
#[test]
fn an_admin_holding_the_may_grant_flag_grants_by_its_admin_path() {
    let (mut lp, ps) = people(3);
    let (pa, pb, pc) = (ps[0], ps[1], ps[2]);
    let t = thing_of(&mut lp, 0, pa);
    let h = thing_of(&mut lp, 0, pa);
    spread(&mut lp);
    grant(&mut lp, 0, t, h, grant_of(Role::Admin));
    grant(&mut lp, 0, h, pb, grant_of(Role::Admin));
    grant(&mut lp, 0, t, pb, may_grant(Role::Write));
    grant(&mut lp, 1, t, pc, grant_of(Role::Read));
    for i in 0..3 {
        let (hd, st) = newest_write(&lp, i, t, pc);
        assert_eq!(one_path(&hd), [h], "peer {i}");
        assert_eq!(st, Some(osis_perm::paths::Status::Applied), "peer {i}");
        assert!(differs_from_afresh(&lp.peers[i].engine).is_empty(), "peer {i}");
    }
}

// spec/permissions.md §2.3 Path's may-grant: every hop lets grant. H holds admin on T (both
// with random epochs); B writes H without the flag, C with it. B's grant on T is refused, though H
// administers T; C's applies as a may-grant grant stating [H].
#[test]
fn a_flagless_writer_grants_nothing_through_an_admin_holder() {
    let (mut lp, ps) = people(4);
    let (pa, pb, pc, pd) = (ps[0], ps[1], ps[2], ps[3]);
    let t = thing_of(&mut lp, 0, pa);
    let h = thing_of(&mut lp, 0, pa);
    spread(&mut lp);
    grant(&mut lp, 0, t, h, grant_of(Role::Admin));
    grant(&mut lp, 0, h, pb, grant_of(Role::Write));
    grant(&mut lp, 0, h, pc, may_grant(Role::Write));
    let refused = lp.peers[1].engine.grant(&t, &pd, &grant_of(Role::Read));
    assert!(matches!(refused, Err(osis_engine::Error::Permission { .. })), "{refused:?}");
    grant(&mut lp, 2, t, pd, grant_of(Role::Read));
    for i in 0..4 {
        let (hd, st) = newest_write(&lp, i, t, pd);
        assert_eq!(one_path(&hd), [h], "peer {i}");
        assert_eq!(st, Some(osis_perm::paths::Status::MayGrant), "peer {i}");
    }
}

// spec/permissions.md §2.3 Path's may-grant, through a record grant: T is minted with admin H. C
// writes H directly without the flag, and through G (C admin of G, G a writer of H with the flag).
// C's grant on T states the path whose every hop lets grant, [G, H], not the shorter [H].
#[test]
fn a_may_grant_grant_by_a_record_grant_states_a_path_letting_grant() {
    let (mut lp, ps) = people(3);
    let (pa, pc, pd) = (ps[0], ps[1], ps[2]);
    let h = actor_of(&mut lp, 0, pa);
    let g = thing_of(&mut lp, 0, pa);
    spread(&mut lp);
    let t = thing_of(&mut lp, 0, h);
    spread(&mut lp);
    // a holder other than its mint admin gives T random epochs (only an admin gives a target
    // with derived epochs random ones)
    let x = thing_of(&mut lp, 0, pa);
    grant(&mut lp, 0, t, x, grant_of(Role::Read));
    grant(&mut lp, 0, h, pc, grant_of(Role::Write));
    grant(&mut lp, 0, h, g, may_grant(Role::Write));
    grant(&mut lp, 0, g, pc, grant_of(Role::Admin));
    grant(&mut lp, 1, t, pd, grant_of(Role::Read));
    for i in 0..3 {
        let (hd, st) = newest_write(&lp, i, t, pd);
        assert_eq!(one_path(&hd), [g, h], "peer {i}");
        assert_eq!(st, Some(osis_perm::paths::Status::MayGrant), "peer {i}");
    }
}

// notes/principles.md Check scaling, spec/permissions.md §2.3 Path's may-grant: finding a
// may-grant grant's path (`Need::MayGrant`: the role on every grant, each giving admin or
// carrying the flag) walks the things reaching its target, as many at 10n unrelated role commits held as at n.
#[test]
fn finding_a_may_grant_grants_path_does_not_grow_with_history() {
    let walked = |n: usize| {
        let (mut lp, ps) = people(3);
        let (pa, pb, pc) = (ps[0], ps[1], ps[2]);
        let t = thing_of(&mut lp, 0, pa);
        let h = thing_of(&mut lp, 0, pa);
        spread(&mut lp);
        grant(&mut lp, 0, t, h, may_grant(Role::Write));
        grant(&mut lp, 0, h, pb, may_grant(Role::Write));
        for _ in 0..n {
            let x = thing_of(&mut lp, 0, pa);
            lp.peers[0].engine.grant(&x, &pb, &grant_of(Role::Read)).unwrap();
        }
        spread(&mut lp);
        osis_base::costs::take();
        lp.peers[1].engine.grant(&t, &pc, &grant_of(Role::Read)).unwrap();
        let c = osis_base::costs::take().iter().find(|x| x.0 == "perm: ways walked").map_or(0, |x| x.2);
        let h_path = one_path(&lp.peers[1].engine.header(&lp.peers[1].engine.commit_ids().into_iter().max_by_key(|id| lp.peers[1].engine.header(id).map(|h| h.ts)).unwrap()).unwrap());
        (c, h_path == [h])
    };
    let (small, large) = (walked(1), walked(10));
    assert!(small.1 && large.1, "the may-grant grant states [H]");
    assert!(small.0 > 0 && small == large, "ways walked at n {small:?} and 10n {large:?}");
}

// spec/permissions.md §1.4 Path, Direct mark; spec/wire.md §4 `marks` (notes/path-form.md, Marks): A
// makes G and T with admin G, takes admin on T by its own grant and removes G's record grant there
// (detaching T from G). A's later content and role writes on T state the empty path with
// its one hop marked direct (A's own grant: the descent is cut, so no unmarked path gives the
// role), and are applied by the engine and by a walk afresh alike: B, granted write, reads A's
// value; no grant write's verdict or final role differs. Before its own grant, A's writes state the
// descent, unmarked; once it holds the grant, the marked hop (the fewest grants), before the detach
// too.
#[test]
fn a_detached_things_owner_states_a_marked_hop() {
    let (mut lp, ps) = people(2);
    let g = actor_of(&mut lp, 0, ps[0]);
    let t = thing_of(&mut lp, 0, g);
    spread(&mut lp);
    let mut m = Mutation::new();
    m.set(t, &REG, &s("before")).unwrap();
    let before = lp.peers[0].commit(m).unwrap().unwrap();
    grant(&mut lp, 0, t, ps[0], grant_of(Role::Admin));
    // A references T from its own node root: detached from G, T is held by that reference
    lp.peers[0].engine.hold(osis_base::Strong(t)).unwrap();
    let mut m = Mutation::new();
    m.set(t, &REG, &s("both routes")).unwrap();
    let both = lp.peers[0].commit(m).unwrap().unwrap();
    remove(&mut lp, 0, t, g);
    let mut m = Mutation::new();
    m.set(t, &REG, &s("detached")).unwrap();
    let content = lp.peers[0].commit(m).unwrap().unwrap();
    let role = lp.peers[0].engine.grant(&t, &ps[1], &grant_of(Role::Write)).unwrap().commits;
    lp.advance(1000);
    spread(&mut lp);
    let e = &lp.peers[0].engine;
    let path = |id| match &e.header(&id).unwrap().path {
        osis_commit::Paths::One(p) => p.clone(),
        x => panic!("{x:?}"),
    };
    assert_eq!(path(before), osis_commit::Path::default(), "the descent, unmarked");
    let marked = osis_commit::Path { purge: 0, things: vec![], direct: 1 };
    assert_eq!(path(content), marked);
    assert_eq!(path(both), marked, "the direct grant, fewer grants than the descent");
    assert!(!role.is_empty() && role.iter().all(|id| path(*id) == marked), "{role:?}");
    assert_eq!(lp.peers[1].engine.get(&t, &ak("t:reg.0")).unwrap(), Some(s("detached")), "B reads A's write");
    assert_eq!(lp.peers[1].engine.core.timelines().role(&ps[1], &t, At::END), Some(Role::Write));
    for p in &lp.peers {
        let d = differs_from_afresh(&p.engine);
        assert!(d.is_empty(), "{d:?}");
        let (paths, ids) = walk_afresh(&p.engine);
        let applied = ids.iter().filter(|(nid, (w, _))| role.contains(&w.0) && matches!(paths.status(nid), Some(osis_perm::paths::Status::Applied))).count();
        assert_eq!(applied, 1, "a walk afresh applies A's grant along the marked hop");
    }
}

// notes/principles.md Check scaling, spec/permissions.md §1.4 Path, Direct mark: finding
// a detached thing's path (A's direct grant, marked) walks the things reaching it, as many at 10n
// unrelated role commits held as at n.
#[test]
fn finding_a_marked_path_does_not_grow_with_history() {
    let walked = |n: usize| {
        let (mut lp, ps) = people(2);
        let g = actor_of(&mut lp, 0, ps[0]);
        let t = thing_of(&mut lp, 0, g);
        spread(&mut lp);
        grant(&mut lp, 0, t, ps[0], grant_of(Role::Admin));
        lp.peers[0].engine.hold(osis_base::Strong(t)).unwrap();
        remove(&mut lp, 0, t, g);
        for _ in 0..n {
            let x = thing_of(&mut lp, 0, g);
            lp.peers[0].engine.grant(&x, &ps[1], &grant_of(Role::Read)).unwrap();
        }
        spread(&mut lp);
        osis_base::costs::take();
        let mut m = Mutation::new();
        m.set(t, &REG, &s("x")).unwrap();
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let c = osis_base::costs::take().iter().find(|x| x.0 == "perm: ways walked").map_or(0, |x| x.2);
        let osis_commit::Paths::One(p) = lp.peers[0].engine.header(&id).unwrap().path.clone() else { panic!("one path") };
        (c, p.direct)
    };
    let (small, large) = (walked(1), walked(10));
    assert!(small.1 == 1 && large.1 == 1, "the marked hop: {small:?} {large:?}");
    assert!(small.0 > 0 && small == large, "ways walked at n {small:?} and 10n {large:?}");
}

/// One shape of `reported_role_is_the_role_a_write_is_checked_by`: three nodes acting for
/// accounts; groups (actors) and a thing T, each minted with a random account as mint admin and
/// held by each node from its node root, by its account's holds or not at all; random grants into
/// the groups and T, each held by an account, a group or the public, at a random role, maybe with
/// may-grant, maybe with an `until`, written by the node that made the target or now and then any
/// node (skipped where it may not); time moves past some `until`s. At every node holding T, the
/// role `Engine::role_on` reports on T (the one `why_role` names) says whether a write on T is
/// accepted. The nodes reaching write on T other than by its record chain or a grant on T itself.
fn reported_role_shape(seed: u64) -> usize {
    let mut r = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut below = |n: u64| {
        r ^= r << 13;
        r ^= r >> 7;
        r ^= r << 17;
        r % n
    };
    let (mut lp, accs) = crate::flows::accounts(3);
    let n = accs.len() as u64;
    let mut admin_of = Vec::new();
    let mut mint = |lp: &mut LocalPeer, actor: bool, below: &mut dyn FnMut(u64) -> u64| {
        let i = below(n) as usize;
        admin_of.push(i);
        let e = &mut lp.peers[i].engine;
        let mut m = Mutation::new();
        let t = if actor { e.new_actor_in(&mut m, accs[i]) } else { e.new_thing(&mut m, accs[i]) };
        m.set(t, &REG, &s("new")).unwrap();
        e.commit(m).unwrap().unwrap();
        lp.sync_all().unwrap();
        // each node holds it from its node root, by its account's holds, or not at all
        for (j, acc) in accs.iter().enumerate() {
            match below(3) {
                0 => lp.hold_at(j, t),
                1 => {
                    let mut m = Mutation::new();
                    m.op(*acc, &ct::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(osis_base::Value::Strong(t)) }).unwrap();
                    lp.peers[j].engine.commit(m).unwrap();
                }
                _ => {}
            }
        }
        t
    };
    let groups: Vec<Tid> = (0..1 + below(4)).map(|_| mint(&mut lp, true, &mut below)).collect();
    let t = mint(&mut lp, false, &mut below);
    let by = *admin_of.last().unwrap();
    spread(&mut lp);
    let targets: Vec<Tid> = groups.iter().copied().chain([t]).collect();
    let holders: Vec<Tid> = groups.iter().chain(&accs).copied().chain([Tid::PUBLIC]).collect();
    let roles = [Role::Read, Role::Write, Role::Admin];
    let mut direct = std::collections::BTreeSet::new();
    for _ in 0..3 + below(8) {
        let k = below(targets.len() as u64) as usize;
        let (target, holder) = (targets[k], holders[below(holders.len() as u64) as usize]);
        if target == holder {
            continue;
        }
        let now = lp.peers[0].engine.now().0;
        let until = (below(3) == 0).then(|| osis_base::Time(now + 1 + below(2000)));
        let g = ct::Grant { role: roles[below(3) as usize], until, may_grant: below(3) == 0, ..grant_of(Role::Read) };
        // mostly the node whose account is its mint admin; else any node, which may grant by a may-grant grant
        let i = if below(4) == 0 { below(n) as usize } else { admin_of[k] };
        if lp.peers[i].engine.grant(&target, &holder, &g).is_ok() {
            direct.insert((target, holder));
            lp.advance(100);
            spread(&mut lp);
        }
    }
    lp.advance(below(3000));
    spread(&mut lp);
    let mut through = 0;
    for (i, acc) in accs.iter().enumerate() {
        let e = &mut lp.peers[i].engine;
        let role = e.role_on(&t).unwrap();
        let why = e.why_role(&t);
        assert!(why.lines().next().is_some_and(|l| l.ends_with(&format!("role {role:?}"))), "seed {seed}: peer {i}: why_role names another role than role_on {role:?}:\n{why}");
        let mut m = Mutation::new();
        m.set(t, &REG, &s(&format!("by {i}"))).unwrap();
        let wrote = e.commit(m);
        // a node writes only what it holds (spec/sync-set.md §2 Writing): no question of its role
        if matches!(wrote, Err(osis_engine::Error::NotHeld(_))) {
            continue;
        }
        assert_eq!(role >= Some(Role::Write), wrote.is_ok(), "seed {seed}: peer {i}: role_on {role:?}, write {wrote:?}:\n{why}");
        through += usize::from(role >= Some(Role::Write) && i != by && !direct.contains(&(t, *acc)));
    }
    through
}

// spec/sync-set.md §2 The node's role, spec/permissions.md §1.4 Path, §1.7 Effective role: the role
// a node reports on a thing is the role its write there is checked by, over random shapes of
// paths through groups. Seeds: OSIS_ROLE_SHAPE_START, OSIS_ROLE_SHAPE_SEEDS (default 0..8).
#[test]
fn reported_role_is_the_role_a_write_is_checked_by() {
    let range = osis_base::testenv::Seeds::from_env("OSIS_ROLE_SHAPE_START", "OSIS_ROLE_SHAPE_SEEDS", 0..8);
    let through = range.run("role_paths::reported_role_is_the_role_a_write_is_checked_by", reported_role_replay, reported_role_shape);
    osis_base::testenv::reach_floor("nodes writing through a group", through, 1, 12);
}

fn reported_role_replay(s: u64) -> String {
    format!("OSIS_ROLE_SHAPE_START={s} OSIS_ROLE_SHAPE_SEEDS=1 cargo test -p osis-engine --test it -- --exact role_paths::reported_role_is_the_role_a_write_is_checked_by")
}

// spec/keys.md §2 Key access (a keyless grant is a role all the same), spec/sync-set.md §2 The node's
// role: B's account holds admin on G, which holds write on T by a grant made keyless by T's
// earlier grant on G; the public reads T. B's node holds write on T: it reports write and its
// write is accepted, though it holds T only for reading by keys.
#[test]
fn a_write_through_a_keyless_grant_is_reported_and_accepted() {
    let (mut lp, accs) = crate::flows::accounts(2);
    let g = actor_of(&mut lp, 0, accs[0]);
    let t = actor_of(&mut lp, 0, accs[0]);
    spread(&mut lp);
    for (on, to, role) in [(g, t, Role::Read), (t, g, Role::Write), (t, Tid::PUBLIC, Role::Read), (g, accs[1], Role::Admin)] {
        lp.peers[0].engine.grant(&on, &to, &grant_of(role)).unwrap();
        spread(&mut lp);
    }
    let e = &mut lp.peers[1].engine;
    assert!(e.why_role(&t).contains("for keys: Some(Read)"), "the grant on the way is keyless:\n{}", e.why_role(&t));
    assert_eq!(e.role_on(&t).unwrap(), Some(Role::Write));
    let mut m = Mutation::new();
    m.set(t, &REG, &s("by b")).unwrap();
    e.commit(m).unwrap().expect("B writes T");
}

// spec/keys.md §11 Writing, §2 Who rotates (keyed): as `a_write_through_a_keyless_grant_is_reported_and_accepted`,
// with C's account reading T. C removes itself (no rotation) and B learns it: T's epoch is blocked
// at B, which may not rotate read through the keyless grant, so its write is refused (failed: it
// named the blocked epoch and sealed later under another, spec/wire.md §4 field 7) and it reports
// read meanwhile (failed: write). Once A's admin rotates, B writes, naming the new epoch.
#[test]
fn a_keyless_writer_blocked_by_a_known_departure_is_refused_until_a_rotation() {
    let (mut lp, accs) = crate::flows::accounts(3);
    let g = actor_of(&mut lp, 0, accs[0]);
    let t = actor_of(&mut lp, 0, accs[0]);
    spread(&mut lp);
    for (on, to, role) in [(g, t, Role::Read), (t, g, Role::Write), (t, Tid::PUBLIC, Role::Read), (g, accs[1], Role::Admin), (t, accs[2], Role::Read)] {
        lp.peers[0].engine.grant(&on, &to, &grant_of(role)).unwrap();
        spread(&mut lp);
    }
    lp.peers[2].engine.lower(&t, &Lowering { holder: accs[2], new: None, retain: None }).unwrap();
    lp.sync(2, 1).unwrap();
    let write = |lp: &mut LocalPeer| {
        let mut m = Mutation::new();
        m.set(t, &REG, &s("by b")).unwrap();
        lp.peers[1].commit(m)
    };
    let before = lp.peers[1].engine.commit_ids().len();
    assert_eq!(lp.peers[1].engine.role_on(&t).unwrap(), Some(Role::Read), "B reports read while its write is refused");
    assert!(matches!(write(&mut lp), Err(osis_engine::Error::Permission { tid, .. }) if tid == t), "B may not rotate T and its epoch is blocked");
    assert_eq!(lp.peers[1].engine.commit_ids().len(), before, "nothing of it stays");
    lp.sync(2, 0).unwrap();
    lp.peers[0].engine.rotate_leaving_out(&t, &[Role::Read], &[]).unwrap().unwrap();
    spread(&mut lp);
    assert_eq!(lp.peers[1].engine.role_on(&t).unwrap(), Some(Role::Write));
    let c = write(&mut lp).unwrap().unwrap();
    let new = lp.peers[1].engine.epochs(&t).and_then(|e| e.read.newest_held().map(|x| x.0));
    assert_eq!(lp.peers[1].engine.header(&c).unwrap().epoch_of(&t).map(|e| e.epoch), new);
}

// spec/sync-set.md §2 Writing (a node writes only what it holds), spec/keys.md §2 Key access:
// as `a_write_through_a_keyless_grant_is_reported_and_accepted` without the public's read, so B's
// node holds T as a stub alone, by a strong, and no read epoch of it (spec/keys.md §11 Writing).
// Its write is refused, and it reports no role.
#[test]
fn a_keyless_grant_without_read_keys_reports_no_role() {
    let (mut lp, accs) = crate::flows::accounts(2);
    let g = actor_of(&mut lp, 0, accs[0]);
    let t = actor_of(&mut lp, 0, accs[0]);
    spread(&mut lp);
    for (on, to, role) in [(g, t, Role::Read), (t, g, Role::Write), (g, accs[1], Role::Admin)] {
        lp.peers[0].engine.grant(&on, &to, &grant_of(role)).unwrap();
        spread(&mut lp);
    }
    lp.hold_at(1, t);
    spread(&mut lp);
    let e = &mut lp.peers[1].engine;
    let mut m = Mutation::new();
    m.set(t, &REG, &s("by b")).unwrap();
    assert!(matches!(e.commit(m), Err(osis_engine::Error::NotHeld(_))), "B holds T as a stub");
    assert_eq!(e.role_on(&t).unwrap(), None, "{}", e.why_role(&t));
}
