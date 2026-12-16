//! Rotation tests (spec/keys.md §13 Rotation duties, spec/keys.md §13 Rotation duties).

#![allow(clippy::unwrap_used)]
use crate::Mutation;
use crate::flows::Lowering;
use crate::local_peer::LocalPeer;
use osis_base::{Role, Tid, Time};
use osis_schema::core_types as ct;
use std::collections::{BTreeMap, BTreeSet};

/// The wall time every rotation test starts at.
pub(crate) const T0: Time = Time(1_700_000_000_000);

/// `n` fresh peers (`LocalPeer::new`, seed 0, at `T0`), synced: built once per test process, each
/// caller handed a copy (notes/test-harnesses.md, Copied worlds).
pub(crate) fn synced(n: usize) -> LocalPeer {
    LocalPeer::cached(&format!("rotation::synced/{n}"), || {
        let mut lp = LocalPeer::new(n, 0, T0).unwrap();
        lp.sync_all().unwrap();
        (lp, ())
    })
    .0
}

/// `synced(n)` and `g`, a thing of peer 0's with random epochs (`target_thing`), granting each of `grants` (peer, role), synced: built
/// once per shape, a copy each call. Returns the peers, `g` and every peer's tid.
pub(super) fn granted(n: usize, grants: &[(usize, Role)]) -> (LocalPeer, Tid, Vec<Tid>) {
    let (lp, (g, tids)) = LocalPeer::cached(&format!("rotation::granted/{n}/{grants:?}"), || {
        let mut lp = synced(n);
        let tids: Vec<Tid> = (0..n).map(|i| lp.peers[i].engine.tid()).collect();
        let g = target_thing(&mut lp, 0);
        for (i, r) in grants {
            lp.peers[0].engine.grant(&g, &tids[*i], &grant(*r)).unwrap();
        }
        lp.sync_all().unwrap();
        (lp, (g, tids))
    });
    (lp, g, tids)
}

/// Delivers every commit of peer `from` to peer `to` without the `secrets.0` deltas of `x`
/// (what a node that does not read `x` gets of them: certificates).
pub(super) fn deliver_without_secrets(lp: &mut LocalPeer, from: usize, to: usize, x: Tid) {
    let synced = lp.synced(to).unwrap();
    lp.send_records(from, to, &synced).unwrap();
    for pk in lp.packages_for(from, to).unwrap() {
        let b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
        let cut = osis_commit::rewrite(&b, |ai| b.header.aspects.get(ai).is_some_and(|a| a.tid == x && a.ak.as_str() == "secrets.0"));
        let _ = lp.peers[to].receive(&cut.encode(), pk.blobs.clone());
    }
}

/// Peers: 0 = the mint admin of `t` (random epochs), 1 = W (a writer, then removed: rotation R1 of read
/// and write), 2 = P (an admin), 3 = N (an admin when `n_first`, else granted later by the
/// caller). Returns R1's commits.
fn removed_writer(n_first: bool) -> (LocalPeer, Tid, Vec<osis_base::CommitId>) {
    let (lp, (t, r1)) = LocalPeer::cached(&format!("rotation::tests::removed_writer/{n_first}"), || {
        let mut grants = vec![(1, Role::Write), (2, Role::Admin)];
        if n_first {
            grants.push((3, Role::Admin));
        }
        let (mut lp, t, tids) = granted(4, &grants);
        let r1 = lp.peers[0].engine.lower(&t, &Lowering { holder: tids[1], new: None, retain: None }).unwrap().commits;
        (lp, (t, r1))
    });
    (lp, t, r1)
}

/// The roles of `t` peer `i` may not encrypt under now (no rotation first).
pub(super) fn blocked_at(lp: &mut LocalPeer, i: usize, t: Tid) -> BTreeSet<Role> {
    lp.peers[i].engine.run(|tx| super::blocked_roles(tx, &tx.core.tid(), &t)).unwrap()
}

/// Whether every holder of each of `things` with key access, at peer `i`, holds a box at each
/// current epoch of its roles with key access (holders without key access are boxed nothing).
pub(super) fn all_boxed(lp: &mut LocalPeer, i: usize, things: &[Tid]) -> bool {
    things.iter().all(|t| {
        let e = lp.peers[i].engine.epochs(t).unwrap();
        let s = lp.peers[i].engine.get_typed(t, &ct::SECRETS).unwrap().unwrap();
        let core = &mut lp.peers[i].engine.core;
        let ms: Vec<osis_keys::Holder> = core.key_holders(t).into_iter().filter(|(holder, _)| super::members::keyed(core, t, holder)).map(|(holder, role)| osis_keys::Holder { holder, role }).collect();
        osis_keys::reseal_needed(t, &s, &e, &ms).is_empty()
    })
}

// spec/keys.md §10 (Covers), §6 (Names): N, granted admin after R1 (R1 removed writer W), holds
// the read epoch with R1, so the epoch covers W's departure there: no rotation.
#[test]
fn a_rotation_covers_its_names() {
    let (mut lp, t, _) = removed_writer(false);
    let n = lp.peers[3].engine.tid();
    lp.peers[0].engine.grant(&t, &n, &grant(Role::Admin)).unwrap();
    lp.sync(0, 3).unwrap();
    let before = newest_read(&lp, 3, t);
    assert!(before.is_some(), "N holds the read epoch");
    assert!(lp.peers[3].engine.departures(&t).unwrap().iter().any(|d| d.holder == lp.peers[1].engine.tid()), "N knows W left");
    assert!(blocked_at(&mut lp, 3, t).is_empty(), "covered");
    assert!(lp.peers[3].engine.ensure_rotated(&t).unwrap().0.commits.is_empty(), "no extra rotation");
    assert!(blocked_at(&mut lp, 0, t).is_empty());
}

/// An actor of peer `i`'s whose keysets carry KEM keys from the first (`LocalPeer::sealable`):
/// a holder other peers grant roles to.
pub(crate) fn sealable_actor(lp: &mut LocalPeer, i: usize) -> Tid {
    let me = lp.peers[i].engine.tid();
    let mut m = Mutation::new();
    let g = lp.peers[i].engine.new_thing(&mut m, me);
    lp.peers[i].commit(m).unwrap();
    lp.sealable(i, g);
    lp.hold(g);
    g
}

/// A thing of peer `i`'s that others hold roles on.
pub(crate) fn target_thing(lp: &mut LocalPeer, i: usize) -> Tid {
    let me = lp.peers[i].engine.tid();
    let mut m = Mutation::new();
    let g = lp.peers[i].engine.new_thing(&mut m, me);
    lp.peers[i].commit(m).unwrap();
    lp.peers[i].engine.set_actor(&g, true).unwrap();
    lp.hold(g);
    g
}

pub(crate) fn grant(role: Role) -> ct::Grant {
    ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }
}

pub(super) fn newest_read(lp: &LocalPeer, i: usize, t: Tid) -> Option<osis_crypto::Epoch> {
    lp.peers[i].engine.epochs(&t).and_then(|e| e.read.newest_held().map(|x| x.0))
}

#[derive(Clone)]
pub(super) struct Rng(pub(super) u64);
impl Rng {
    pub(super) fn next(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// (thing, role, epoch): a secret.
pub(super) type Key = (Tid, Role, osis_crypto::Epoch);

/// Every (thing, role, epoch) of `things` a party holding `known` opens from the `secrets.0`
/// peer `i` holds of them: a box to `party` itself, or to a holder at a keyset (sealed) or
/// secret (symmetric) epoch known, and what the history box of an epoch known lists,
/// transitively. What a departed party that kept its secrets can read, whatever its own node
/// does.
pub(super) fn openable(lp: &mut LocalPeer, i: usize, things: &[Tid], party: Tid, known: BTreeSet<Key>) -> BTreeSet<Key> {
    openable_but(lp, i, things, party, known, &BTreeSet::new())
}

/// `openable` with the boxes in `skip` (thing, role, epoch, holder) left aside.
pub(super) fn openable_but(lp: &mut LocalPeer, i: usize, things: &[Tid], party: Tid, known: BTreeSet<Key>, skip: &BTreeSet<(Tid, Role, osis_crypto::Epoch, Tid)>) -> BTreeSet<Key> {
    let states: Vec<(Tid, ct::Secrets)> = things.iter().filter_map(|a| lp.peers[i].engine.get_typed(a, &ct::SECRETS).unwrap().map(|s| (*a, s))).collect();
    let mut secrets = BTreeMap::new();
    for p in &lp.peers {
        secrets.extend(held_secrets(p, things));
    }
    opens_in(lp, &states, &secrets, party, known, skip)
}

/// The secrets of `things` node `p` holds.
pub(super) fn held_secrets(p: &crate::local_peer::Peer, things: &[Tid]) -> BTreeMap<Key, osis_crypto::Secret32> {
    let mut out = BTreeMap::new();
    for a in things {
        let e = p.engine.epochs(a).unwrap_or_default();
        for r in osis_keys::ROLES {
            out.extend(e.role(r).held().map(|(x, s)| ((*a, r, x), s.secret().clone())));
        }
    }
    out
}

/// `openable_but` over `states` (thing, `secrets.0` state; a thing may have several), with
/// `secrets` opening history boxes (the test sees every secret; the party has the key it opens).
pub(super) fn opens_in(lp: &LocalPeer, states: &[(Tid, ct::Secrets)], secrets: &BTreeMap<Key, osis_crypto::Secret32>, party: Tid, known: BTreeSet<Key>, skip: &BTreeSet<(Tid, Role, osis_crypto::Epoch, Tid)>) -> BTreeSet<Key> {
    opens_by(lp, states, secrets, party, known, skip).into_keys().collect()
}

/// How a party came to open a secret (`opens_by`).
#[derive(Clone, Debug)]
pub(super) enum Via {
    /// Known from the start.
    Known,
    /// A box (thing, role, epoch, holder): to the party itself, or sealed, wrapped or jointly
    /// sealed at the holder's keysets (role, epochs) opened before.
    Box(Tid, Role, osis_crypto::Epoch, Tid, Vec<osis_crypto::Epoch>),
    /// The history box of this epoch, opened before, lists it.
    History(Key),
}

/// `opens_in`, each secret opened with the first way found to it.
pub(super) fn opens_by(lp: &LocalPeer, states: &[(Tid, ct::Secrets)], secrets: &BTreeMap<Key, osis_crypto::Secret32>, party: Tid, known: BTreeSet<Key>, skip: &BTreeSet<(Tid, Role, osis_crypto::Epoch, Tid)>) -> BTreeMap<Key, Via> {
    opens_from(states, secrets, party, known, &self_opened(lp, states, party), skip)
}

/// The secrets of `states` boxed to `party` itself (a node thing, its secrets its node's own),
/// as its node opens them: the KEM opens of `opens_by`, which a caller asking of one party
/// several times computes once (`opens_from`).
pub(super) fn self_opened(lp: &LocalPeer, states: &[(Tid, ct::Secrets)], party: Tid) -> Vec<(Key, Via)> {
    let mut out = Vec::new();
    if let Some(e) = lp.peers.iter().find(|p| p.engine.tid() == party).and_then(|p| p.engine.core.epochs(&party)) {
        for (a, s) in states {
            for o in osis_keys::open_boxes(a, s, &osis_keys::Opener { holder: party, epochs: &e }).0 {
                out.push(((*a, o.role, o.epoch), Via::Box(*a, o.role, o.epoch, party, vec![])));
            }
        }
    }
    out
}

/// `opens_by`, given what `self_opened` opens of the same `states` to `party`.
pub(super) fn opens_from(states: &[(Tid, ct::Secrets)], secrets: &BTreeMap<Key, osis_crypto::Secret32>, party: Tid, known: BTreeSet<Key>, own: &[(Key, Via)], skip: &BTreeSet<(Tid, Role, osis_crypto::Epoch, Tid)>) -> BTreeMap<Key, Via> {
    use osis_keys::aspects::from_schema;
    let mut out: BTreeMap<Key, Via> = known.into_iter().map(|k| (k, Via::Known)).collect();
    for (k, v) in own {
        out.entry(*k).or_insert_with(|| v.clone());
    }
    loop {
        let n = out.len();
        for (a, s) in states {
            for (k, b) in &s.boxes {
                let Ok(e) = from_schema(&k.epoch) else { continue };
                if skip.contains(&(*a, k.role, e, k.holder.0)) {
                    continue;
                }
                // a joint box opens for a holder of each keyset it names
                let via = osis_keys::box_keysets(b);
                if k.holder == osis_base::Weak(party) || !via.is_empty() && via.iter().all(|x| out.contains_key(&(k.holder.0, k.role, *x))) {
                    out.entry((*a, k.role, e)).or_insert(Via::Box(*a, k.role, e, k.holder.0, via));
                }
            }
            // a history box opened under a secret known carries the earlier secrets it lists
            for (k, c) in &s.history {
                let Ok(e) = from_schema(&k.epoch) else { continue };
                let Some(x) = out.contains_key(&(*a, k.role, e)).then(|| secrets.get(&(*a, k.role, e))).flatten() else { continue };
                if let Ok(osis_crypto::HistoryEntry { earlier, .. }) = osis_crypto::open_history(x, a, k.role, &e, c) {
                    for (y, _) in earlier {
                        out.entry((*a, k.role, y)).or_insert(Via::History((*a, k.role, e)));
                    }
                }
            }
        }
        if out.len() == n {
            return out;
        }
    }
}

/// The epochs of `things` whose secrets peer `i` holds.
pub(super) fn held_by(lp: &LocalPeer, i: usize, things: &[Tid]) -> BTreeSet<(Tid, Role, osis_crypto::Epoch)> {
    let mut out = BTreeSet::new();
    for a in things {
        if let Some(e) = lp.peers[i].engine.epochs(a) {
            for r in osis_keys::ROLES {
                out.extend(e.role(r).held().map(|(ep, _)| (*a, r, ep)));
            }
        }
    }
    out
}

/// Peer `i`'s newest read epoch of each of `things` that `party` opens from `known`.
pub(super) fn leaked(lp: &mut LocalPeer, i: usize, things: &[Tid], party: Tid, known: BTreeSet<(Tid, Role, osis_crypto::Epoch)>) -> Vec<Tid> {
    let o = openable(lp, i, things, party, known);
    things.iter().filter(|t| newest_read(lp, i, **t).is_some_and(|e| o.contains(&(**t, Role::Read, e)))).copied().collect()
}

/// Rounds of every peer of `admins` acting alone on every thing of `things` (the cascade,
/// then the re-seal trigger), synced after each, until nothing changes; the rounds taken.
pub(super) fn settle(lp: &mut LocalPeer, admins: &[usize], things: &[Tid]) -> usize {
    for round in 0..8 {
        let mut n = 0;
        for &p in admins {
            for x in things {
                n += lp.peers[p].engine.ensure_rotated(x).unwrap().0.commits.len();
                n += lp.peers[p].engine.upkeep_after_pass(x).unwrap().commits.len();
            }
            lp.sync_all().unwrap();
        }
        if n == 0 {
            return round;
        }
    }
    panic!("no fixpoint in 8 rounds");
}

/// Peer `i` rotates `rot` of `g` (no departure), boxing every holder the rules give but those of
/// `leave`, each boxed only up to its role there (none at `None`): a rotation that, by the seal
/// rule or by design, leaves them out. The epochs it made.
pub(crate) fn rotate_as(lp: &mut LocalPeer, i: usize, g: Tid, rot: &BTreeSet<Role>, leave: &[(Tid, Option<Role>)]) -> crate::Result<Vec<osis_crypto::Epoch>> {
    lp.peers[i].engine.run(|tx| {
        let held = tx.core.epochs(&g).unwrap();
        let holders = super::recipients(tx, &tx.core.tid(), &g, leave)?;
        let mut m = Mutation::new();
        let r = super::rotation_into(tx, &mut m, g, rot, &held, &holders, crate::rotation::Departs::No)?;
        crate::engine::Engine::commit_tx(tx, m)?;
        super::record(tx, g, &r)?;
        Ok(r.rotated.iter().map(|x| x.epoch).collect())
    })
}

/// Peer `i` rotates `rot` of `g` random (tests whose premise is a thing with random epochs: its
/// mint admin boxed, an admin box to write over).
pub(crate) fn rotate_random(lp: &mut LocalPeer, i: usize, g: Tid, rot: &BTreeSet<Role>) {
    lp.peers[i].engine.run(|tx| {
        tx.random.push(g);
        let held = tx.core.epochs(&g).unwrap();
        let holders = super::recipients(tx, &tx.core.tid(), &g, &[])?;
        let mut m = Mutation::new();
        let r = super::rotation_into(tx, &mut m, g, rot, &held, &holders, crate::rotation::Departs::No)?;
        crate::engine::Engine::commit_tx(tx, m)?;
        super::record(tx, g, &r)
    })
    .unwrap();
}

/// Peer `i` rotates `roles` of `a` as a hostile writer would: boxing every current holder,
/// itself only at `keep` (the role it is about to keep), so the box rule finds no box for it
/// at the roles it leaves, while it holds the new secrets.
fn rotate_unboxed(lp: &mut LocalPeer, i: usize, a: Tid, roles: &[Role], keep: Option<Role>) {
    let me = lp.peers[i].engine.tid();
    rotate_as(lp, i, a, &roles.iter().copied().collect(), &[(me, keep)]).unwrap();
}

// spec/keys.md §10 (covers by names): Alice's thing N, her tag T shared with Bob; T a writer
// of N, then removed, then granted read again: her removal's rotation names T's departure, so
// it covers it and the re-grant goes through without another rotation.
#[test]
fn regrant_after_tag_removal() {
    let mut lp = synced(2);
    let bob = lp.peers[1].engine.tid();
    let tag = sealable_actor(&mut lp, 0);
    let n = sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&tag, &bob, &grant(Role::Write)).unwrap();
    lp.peers[0].engine.grant(&n, &tag, &grant(Role::Write)).unwrap();
    lp.peers[0].engine.lower(&n, &Lowering { holder: tag, new: None, retain: None }).unwrap();
    lp.peers[0].engine.grant(&n, &tag, &grant(Role::Read)).unwrap();
    assert!(lp.peers[0].engine.ensure_rotated(&n).unwrap().1.is_empty(), "covered");
}

// spec/keys.md §15 (No secret taken back: a box applied before the grant that makes it the
// node's is taken once the grant applies): A grants N read (G) and
// rotates (R, boxing N). N receives R before `g`'s creation, so R waits and its box is read as
// pending (reading only); then the creation, so R applies while N holds no grant (its box kept
// out); then G, with N reloaded, restarted or neither between. N holds R's epoch as it does receiving them in
// order. Fails when only a box giving a secret not held even for reading counts as kept out (the
// pending read hid it), or when a reload forgets the box kept out (`Indexes::untaken`).
#[test]
fn box_applied_before_its_grant_is_taken_after_a_pending_read() {
    for (late, reopen) in [(false, ""), (true, ""), (true, "reload"), (true, "restart")] {
        let mut lp = synced(2);
        let (a, n) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid());
        // not shown to N: its record comes late
        let g = target_thing(&mut lp, 0);
        let grant: BTreeSet<_> = lp.peers[0].engine.grant(&g, &n, &grant(Role::Read)).unwrap().commits.into_iter().collect();
        let r = lp.peers[0].engine.rotate_boxing_only(&[g], &[Role::Read], &[a, n]).unwrap().unwrap();
        let e = newest_read(&lp, 0, g).unwrap();
        let all = lp.packages_for(0, 1).unwrap();
        let (rest, g_pks): (Vec<_>, Vec<_>) = all.iter().filter(|pk| pk.id != r).partition(|pk| !grant.contains(&pk.id));
        if late {
            let rp = all.iter().find(|pk| pk.id == r).unwrap();
            lp.peers[1].receive(&rp.bytes, rp.blobs.clone()).unwrap();
            assert!(lp.peers[1].engine.epochs(&g).is_some_and(|x| x.read.reading_secret(&e).is_some()), "R's box is not read as pending");
            for pk in rest {
                lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
            }
            assert!(lp.peers[1].engine.core.ix.commits.contains_key(&r), "R does not apply before G");
            assert!(lp.peers[1].engine.epochs(&g).is_none_or(|x| x.read.secret(&e).is_none()), "N holds R's epoch before its grant");
            match reopen {
                "reload" => lp.peers[1].engine.reload().unwrap(),
                "restart" => lp.peers[1].restart(7).unwrap(),
                _ => {}
            }
            for pk in g_pks {
                lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
            }
        } else {
            for pk in all.iter().filter(|pk| pk.id != r).chain(all.iter().filter(|pk| pk.id == r)) {
                lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
            }
        }
        // G is taken as its fire comes
        lp.tell_unless_held(1).unwrap();
        assert!(lp.peers[1].engine.epochs(&g).is_some_and(|x| x.read.secret(&e).is_some()), "late {late}, {reopen}: N lacks R's epoch");
    }
}

// spec/keys.md §15 No secret taken back: a node whose roles on a thing give only sync
// takes the sync secret from a box, whichever came first, the box or the lowering. Peer 0 grants
// peer 1 read on `g`, then lowers it to sync; peer 1 receives the two in order, or the lowering
// first: either way it holds `g`'s sync secret (kept in a blind store) and no read secret. Fails with every
// role kept out below read (the lowering first left peer 1 nothing, for good).
#[test]
fn a_sync_holder_takes_the_sync_secret_in_any_order() {
    for lowering_first in [false, true] {
        let mut lp = synced(2);
        let b = lp.peers[1].engine.tid();
        let g = sealable_actor(&mut lp, 0);
        lp.sync(0, 1).unwrap();
        let granted = lp.peers[0].engine.grant(&g, &b, &grant(Role::Read)).unwrap().commits;
        let lower = lp.peers[0].engine.lower(&g, &Lowering { holder: b, new: Some(grant(Role::Sync)), retain: None }).unwrap().commits;
        let order = if lowering_first { [lower, granted] } else { [granted, lower] };
        for c in order.iter().flatten() {
            let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
            lp.deliver(1, &pk).unwrap();
        }
        lp.peers[1].engine.drop_lost_secrets().unwrap();
        assert_eq!(lp.peers[1].engine.core.role_now(&b, &g), Some(Role::Sync), "lowering first {lowering_first}");
        let e = lp.peers[1].engine.epochs(&g);
        let held = e.as_ref().map(|e| (e.role(Role::Sync).holds_any(), e.role(Role::Read).holds_any()));
        assert_eq!(held, Some((true, false)), "lowering first {lowering_first}: (sync, read) held");
    }
}

// spec/keys.md §15 Lost access: a holder lowered and still reading holds what a node only ever
// given the lower role does: no secret of a role above it, live or loaded afresh. Peer 0 lowers
// peer 1 from admin to write and from write to read on `g`, directly or through `p`, an actor
// peer 1 is admin of: peer 1 keeps the lower role's secrets and drops those above it. Fails with
// every role's secrets kept while it reads (`may_hold` by read alone), or with a lowering still
// reading judged a loss by the time alone (`held_need`).
#[test]
fn a_holder_lowered_drops_the_secrets_above_its_role() {
    for (from, to) in [(Role::Admin, Role::Write), (Role::Write, Role::Read)] {
        for through in [false, true] {
            let what = format!("{from:?} to {to:?}, through {through}");
            let mut lp = synced(2);
            let b = lp.peers[1].engine.tid();
            let g = target_thing(&mut lp, 0);
            let holder = if through { sealable_actor(&mut lp, 1) } else { b };
            lp.sync_all().unwrap();
            lp.grant_through(0, g, holder, &grant(from));
            lp.sync_all().unwrap();
            assert!(holds_role(&lp, 1, g, from), "{what}: granted, it holds {from:?}'s secrets");
            lp.peers[0].engine.lower(&g, &Lowering { holder, new: Some(grant(to)), retain: None }).unwrap();
            lp.sync_all().unwrap();
            // as node-sync's drop does: due, by no `until`
            assert!(lp.peers[1].engine.lost_due(&g).unwrap(), "{what}: its drop is due");
            lp.peers[1].engine.drop_lost_secrets().unwrap();
            lp.sync_all().unwrap();
            assert_eq!(lp.peers[1].engine.role_on(&g).unwrap(), Some(to), "{what}");
            assert!(holds_role(&lp, 1, g, to), "{what}: it keeps {to:?}'s secrets");
            assert!(!holds_role(&lp, 1, g, from), "{what}: it holds {from:?}'s secrets");
            lp.peers[1].engine.check_index();
        }
    }
}

/// Whether peer `i` holds a secret of `g`'s role `r`, for reading only or not.
fn holds_role(lp: &LocalPeer, i: usize, g: Tid, r: Role) -> bool {
    lp.peers[i].engine.epochs(&g).is_some_and(|e| e.role(r).epochs().any(|(_, x)| x.secret.is_some()))
}

// spec/keys.md §15 Lost access (What a drop took comes back only by a box applied valid): admin
// peer 1 rotates admin on `g` while peer 0, not having seen it, lowers it to write. Its rotation
// is invalid and boxes it the new admin secret, given for reading only: the drop takes it, and
// neither the next reading of `g`'s invalid parts nor a load gives it back. Fails with the
// invalid box left unsealed (`seal_invalid` in `drop_above`).
#[test]
fn a_lowered_admins_own_invalid_rotation_gives_back_nothing() {
    let mut lp = synced(2);
    let b = lp.peers[1].engine.tid();
    let g = target_thing(&mut lp, 0);
    lp.grant_through(0, g, b, &grant(Role::Admin));
    lp.sync_all().unwrap();
    rotate_random(&mut lp, 1, g, &BTreeSet::from([Role::Admin]));
    lp.peers[0].engine.lower(&g, &Lowering { holder: b, new: Some(grant(Role::Write)), retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    lp.sync_all().unwrap();
    assert_eq!(lp.peers[1].engine.role_on(&g).unwrap(), Some(Role::Write));
    assert!(!holds_role(&lp, 1, g, Role::Admin), "it holds admin secrets");
    lp.peers[1].engine.check_index();
}

// spec/keys.md §15 Lost access (What a drop took comes back only by a box applied valid): admin
// peer 1 rotates read on `g` while peer 0, not having seen it, lowers it to sync. Its rotation is
// invalid and boxes it the new read secret, given for reading only: the drop takes it, keeps `g`
// in a blind store. The rotation forgotten whole and taken again (as a box-only commit is, by the
// drop and its pull anew), its box gives back nothing, so the loss is not seen anew (world seed
// 129050663643: a drop and refetch each pass, without end). Fails with the seal going with the
// forgotten commit.
#[test]
fn an_invalid_box_taken_again_after_the_drop_gives_back_nothing() {
    let mut lp = synced(2);
    let b = lp.peers[1].engine.tid();
    let g = target_thing(&mut lp, 0);
    lp.grant_through(0, g, b, &grant(Role::Admin));
    lp.sync_all().unwrap();
    rotate_random(&mut lp, 1, g, &BTreeSet::from([Role::Read]));
    lp.peers[0].engine.lower(&g, &Lowering { holder: b, new: Some(grant(Role::Sync)), retain: None }).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(lp.peers[1].engine.role_on(&g).unwrap(), Some(Role::Sync));
    assert!(holds_role(&lp, 1, g, Role::Read), "its own rotation gives read for reading");
    let rot = *lp.peers[1].engine.core.ix.commits.iter().find(|(_, m)| m.view.author == b && m.header.kind.is_role() && m.header.aspect_index(&g, "secrets.0").is_some()).expect("its rotation").0;
    assert_eq!(lp.peers[1].engine.drop_lost_secrets().unwrap(), vec![g]);
    assert!(!holds_role(&lp, 1, g, Role::Read), "dropped, it holds read secrets");
    lp.peers[1].engine.forget_commits(&[rot]).unwrap();
    lp.sync_all().unwrap();
    assert!(lp.peers[1].engine.core.ix.commits.contains_key(&rot), "its rotation is taken again");
    assert!(!holds_role(&lp, 1, g, Role::Read), "taken again, its box gives read back");
    assert!(lp.peers[1].engine.drop_lost_secrets().unwrap().is_empty(), "the loss is seen anew");
    lp.peers[1].engine.check_index();
}

/// A step of an arrival-order history (`Arrival::play`): peer `by` grants N read, removes N, or
/// rotates read and write boxing A, B, M and N; a sync between two peers.
#[derive(Clone, Copy, Debug)]
enum Step {
    GrantN(usize),
    RemoveN(usize),
    Rotate(usize),
    Sync(usize, usize),
}

/// An arrival-order world: admins A (0) and B (1) and
/// writer M (2) of `g` play the steps and settle; N (3) and O (4, never granted) are to receive
/// every commit A sends each (`lists`, by commit ID; `all`, their union in commit order,
/// `first_g` the index of `g`'s oldest).
struct Arrival {
    lp: LocalPeer,
    g: Tid,
    /// Whether N is a reader where every commit is held.
    n_in: bool,
    lists: Vec<BTreeMap<osis_base::CommitId, crate::local_peer::Package>>,
    all: Vec<osis_base::CommitId>,
    first_g: usize,
}

impl Arrival {
    fn play(steps: &[Step]) -> Arrival {
        let mut lp = synced(5);
        let tids: Vec<Tid> = (0..5).map(|i| lp.peers[i].engine.tid()).collect();
        let g = sealable_actor(&mut lp, 0);
        lp.peers[0].engine.grant(&g, &tids[1], &grant(Role::Admin)).unwrap();
        lp.peers[0].engine.grant(&g, &tids[2], &grant(Role::Write)).unwrap();
        for b in 1..3 {
            lp.sync(0, b).unwrap();
        }
        let n = tids[3];
        for st in steps {
            match *st {
                Step::GrantN(by) => drop(lp.peers[by].engine.grant(&g, &n, &grant(Role::Read)).unwrap()),
                Step::RemoveN(by) => drop(lp.peers[by].engine.lower(&g, &Lowering { holder: n, new: None, retain: None }).unwrap()),
                Step::Rotate(by) => drop(lp.peers[by].engine.rotate_boxing_only(&[g], &[Role::Read, Role::Write], &tids[..4]).unwrap()),
                Step::Sync(a, b) => lp.sync(a, b).unwrap(),
            }
        }
        // the authors settle among themselves (rotations due, re-seals)
        for _ in 0..4 {
            for (a, b) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
                lp.sync(a, b).unwrap();
            }
            for p in 0..3 {
                let e = &mut lp.peers[p].engine;
                e.ensure_rotated(&g).unwrap();
                e.upkeep_rotations(&g).unwrap();
                e.upkeep_after_pass(&g).unwrap();
            }
        }
        // whether N is a reader where every commit is held (the steps' guess is not: removals
        // and grants cross)
        let n_in = lp.peers[0].engine.core.role_now(&n, &g).is_some();
        // what A sends N and O, by commit ID: what each syncs, and `g`'s units where it reads
        // `g` (it syncs them once it holds `g`'s record); the orders permute `all`, the union,
        // and each receiver takes those it is sent
        let gs: BTreeSet<crate::sync::Unit> = lp.peers[0].engine.unit_head(&g).map(|_| crate::sync::Unit::thing(g)).into_iter().collect();
        let sent: Vec<Vec<crate::local_peer::Package>> = [(3, n_in), (4, false)]
            .into_iter()
            .map(|(i, reads)| {
                let mut synced = lp.synced(i).unwrap();
                if reads {
                    synced.extend(gs.iter().map(|u| (*u, crate::sync::Holding::Read)));
                }
                lp.packages_under(0, &synced).unwrap()
            })
            .collect();
        let mut all: Vec<osis_base::CommitId> = Vec::new();
        for pk in sent.iter().flatten() {
            if !all.contains(&pk.id) {
                all.push(pk.id);
            }
        }
        let lists = sent.into_iter().map(|v| v.into_iter().map(|p| (p.id, p)).collect()).collect();
        let first_g = all.iter().position(|id| lp.peers[0].engine.header(id).is_some_and(|h| h.aspects.iter().any(|a| a.tid == g))).unwrap();
        Arrival { lp, g, n_in, lists, all, first_g }
    }

    /// A copy of the world, N and O given every commit in `order` (indices into `all`), each
    /// again, as node-sync fetches what it threw out, until nothing applies; the lost-access
    /// trigger run after each.
    fn deliver(&mut self, order: &[usize]) -> LocalPeer {
        let mut lp = self.lp.copy().unwrap();
        for (i, list) in [3, 4].into_iter().zip(&self.lists) {
            // the grants' signals, which travel apart from the commits
            lp.tell_unless_held(i).unwrap();
            for _ in 0..=self.all.len() {
                let mut applied = false;
                for pk in order.iter().filter_map(|j| list.get(&self.all[*j])) {
                    let r = lp.peers[i].receive(&pk.bytes, pk.blobs.clone());
                    if let Err(e) = &r {
                        assert_ne!(osis_base::Classified::class(e), osis_base::ErrorClass::Local, "receiving fails the node: {e}");
                    }
                    applied |= matches!(r, Ok(crate::Ingested::Applied(_)));
                    // the lost-access trigger, as node-sync runs it every step
                    lp.peers[i].engine.role_duties().unwrap();
                }
                if !applied {
                    break;
                }
            }
        }
        lp
    }

    /// The secrets of `g` peer `i` of `lp` holds.
    fn held(&self, lp: &LocalPeer, i: usize) -> BTreeSet<Key> {
        held_secrets(&lp.peers[i], &[self.g]).into_keys().collect()
    }
}

// spec/keys.md §14 (re-seal; replaces no box the holder has), spec/keys.md §1 (concurrent epochs stand): A and D rotate G's
// write concurrently, D's rotation leaving writer B out, so B lacks a box and the secret at D's
// concurrent epoch. B, holding only A's concurrent epoch, writes no re-seal of itself (before: one boxing A's concurrent epoch alone
// on every pass); A, holding both, re-seals B once, a box at each concurrent epoch: then nothing more is due.
#[test]
fn concurrent_epochs_reseal_reaches_fixpoint() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Write)]);
    let b = tids[1];
    rotate_unboxed(&mut lp, 0, g, &[Role::Write], Some(Role::Write));
    rotate_as(&mut lp, 2, g, &[Role::Write].into(), &[(b, Some(Role::Read))]).unwrap();
    lp.sync_all().unwrap();
    let e = lp.peers[1].engine.epochs(&g).unwrap();
    assert_eq!(e.write.current().len(), 2, "write has two concurrent epochs");
    assert_eq!(e.write.current().iter().filter(|x| e.write.secret(x).is_some()).count(), 1, "B holds one concurrent epoch");
    for pass in 0..3 {
        assert!(lp.peers[1].engine.upkeep_after_pass(&g).unwrap().commits.is_empty(), "B re-sealed itself on pass {pass}");
        lp.sync_all().unwrap();
    }
    assert_eq!(lp.peers[0].engine.upkeep_after_pass(&g).unwrap().commits.len(), 1, "A re-seals B");
    lp.sync_all().unwrap();
    // a re-seal or history add left due, once
    let mut rounds = Vec::new();
    loop {
        let n: usize = (0..3).map(|p| lp.peers[p].engine.upkeep_after_pass(&g).unwrap().commits.len()).sum();
        lp.sync_all().unwrap();
        rounds.push(n);
        if n == 0 || rounds.len() > 4 {
            break;
        }
    }
    assert!(rounds.len() <= 3 && rounds.iter().all(|n| *n <= 1), "a fixpoint after at most one re-seal or history add: {rounds:?}");
    for p in 0..3 {
        assert!(all_boxed(&mut lp, p, &[g]), "peer {p}: every holder boxed");
    }
    let e = lp.peers[1].engine.epochs(&g).unwrap();
    assert!(e.write.current().iter().all(|x| e.write.secret(x).is_some()), "B holds every current secret");
}

// spec/keys.md §14 (re-seal: a node holding one concurrent epoch re-seals at it): B and D, writers of
// G, rotate its write concurrently, each leaving the other out, so each holds only its own
// concurrent epoch; A, the one node holding both, never re-seals. B and D re-seal each other at the concurrent epoch
// each holds and reach a fixpoint with both concurrent epochs held (requiring every concurrent epoch's secret of a
// re-sealer stranded them until A).
#[test]
fn concurrent_epochs_resealed_without_a_node_holding_every_one() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Write)]);
    let (b, d) = (tids[1], tids[2]);
    for (i, other) in [(1, d), (2, b)] {
        rotate_as(&mut lp, i, g, &[Role::Write].into(), &[(other, Some(Role::Read))]).unwrap();
    }
    lp.sync_all().unwrap();
    for p in [1, 2] {
        let e = lp.peers[p].engine.epochs(&g).unwrap();
        assert_eq!(e.write.current().len(), 2, "write has two concurrent epochs");
        assert_eq!(e.write.current().iter().filter(|x| e.write.secret(x).is_some()).count(), 1, "peer {p} holds one concurrent epoch");
    }
    for _ in 0..3 {
        for p in [1, 2] {
            lp.peers[p].engine.upkeep_after_pass(&g).unwrap();
        }
        lp.sync_all().unwrap();
    }
    for p in [1, 2] {
        assert!(lp.peers[p].engine.upkeep_after_pass(&g).unwrap().commits.is_empty(), "peer {p}: fixpoint");
        let e = lp.peers[p].engine.epochs(&g).unwrap();
        assert!(e.write.current().iter().all(|x| e.write.secret(x).is_some()), "peer {p} holds both concurrent epochs");
    }
    for p in 0..3 {
        assert!(all_boxed(&mut lp, p, &[g]), "peer {p}: every holder boxed at both concurrent epochs");
    }
}

// spec/keys.md §14 (re-seal: the trigger boxes the epochs the holder lacks a box at),
// spec/keys.md §4 (Boxes: a box replaced is a removal): B and D, writers of G, rotate its
// write concurrently, D leaving B out. A, holding both concurrent epochs, re-seals B (the trigger's re-seals
// alone) at D's concurrent epoch alone: B's box at its own concurrent epoch stays as it was
// (a re-seal replacing it removed a box, which a re-sealer holding its role through a holder
// it does not show may not).
#[test]
fn reseal_puts_missing_boxes_replaces_none() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Write)]);
    let b = tids[1];
    rotate_leaving_out(&mut lp, 1, g, &[Role::Write].into(), &[]);
    rotate_leaving_out(&mut lp, 2, g, &[Role::Write].into(), &[1]);
    lp.sync_all().unwrap();
    let e = lp.peers[0].engine.epochs(&g).unwrap();
    assert_eq!(e.write.current().len(), 2, "write has two concurrent epochs");
    assert_eq!(lp.peers[0].engine.rotated_already(&g).unwrap(), Some(BTreeSet::new()), "A merges nothing");
    let before = lp.peers[0].engine.get_typed(&g, &ct::SECRETS).unwrap().unwrap();
    let had: BTreeMap<ct::BoxKey, ct::SecretBox> = before.boxes.iter().filter(|(k, _)| k.holder == osis_base::Weak(b)).map(|(k, v)| (k.clone(), v.clone())).collect();
    assert!(!all_boxed(&mut lp, 0, &[g]), "B lacks a box at D's concurrent epoch");
    lp.peers[0]
        .engine
        .run(|tx| {
            for (m, roles) in super::reseal_candidates(tx, &g)? {
                super::reseal_one(tx, g, m, &roles, super::Reseal::Missing)?;
            }
            Ok(())
        })
        .unwrap();
    let after = lp.peers[0].engine.get_typed(&g, &ct::SECRETS).unwrap().unwrap();
    for (k, v) in &had {
        assert_eq!(after.boxes.get(k), Some(v), "B's box at {k:?} replaced");
    }
    assert!(all_boxed(&mut lp, 0, &[g]), "B boxed at both concurrent epochs");
}

// spec/keys.md §13 (orphaned): a node that may rotate r rotates while a current epoch of r is orphaned,
// spec/keys.md §14 (the epoch is orphaned and rotated): every holder ends reading everything: writer W rotates G's read
// leaving A, the mint admin, out, and A lowers W to read: the readers alone hold W's epoch, so
// nobody may re-seal A at it. A rotates read; the readers add W's epoch to the new epoch's
// history, and A reads it.
#[test]
fn orphaned_epoch_rotated() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Read)]);
    rotate_leaving_out(&mut lp, 1, g, &[Role::Read].into(), &[0]);
    lp.sync_all().unwrap();
    let w = newest_read(&lp, 1, g).unwrap();
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Read)), retain: None }).unwrap();
    lp.sync_all().unwrap();
    for _ in 0..3 {
        for p in 0..3 {
            lp.peers[p].engine.ensure_rotated(&g).unwrap();
            lp.peers[p].engine.upkeep_after_pass(&g).unwrap();
        }
        lp.sync_all().unwrap();
    }
    assert!(lp.peers[0].engine.epochs(&g).unwrap().read.secret(&w).is_some(), "A reads W's epoch");
    for p in 0..3 {
        assert!(all_boxed(&mut lp, p, &[g]), "peer {p}: every holder boxed");
    }
}

// spec/keys.md §9 (Established), §13 (orphaned): by a rotation commit held with its `secrets.0` delta; orphaned is judged from the boxes held, so it needs that: writer W rotates G's read; writer V gets the
// rotation without its boxes (a certificate). W's epoch is not current at V, so V, lacking it,
// finds nothing orphaned and rotates nothing; W's boxes then reach it.
#[test]
fn rotation_without_its_boxes_orphans_nothing() {
    let (mut lp, g, _) = granted(3, &[(1, Role::Write), (2, Role::Write)]);
    rotate_leaving_out(&mut lp, 1, g, &[Role::Read].into(), &[]);
    let w = newest_read(&lp, 1, g).unwrap();
    deliver_without_secrets(&mut lp, 1, 2, g);
    let v = &mut lp.peers[2].engine;
    assert!(!v.epochs(&g).unwrap().read.current().contains(&w), "W's epoch current without its boxes");
    assert_eq!(v.rotated_already(&g).unwrap(), Some(BTreeSet::new()), "V rotates nothing");
    lp.sync_all().unwrap();
    assert!(lp.peers[2].engine.epochs(&g).unwrap().read.secret(&w).is_some(), "W's boxes reach V");
}

// spec/sync-set.md §2 Node closure, spec/keys.md §11 Writing: peer 1's write grant on G reaches
// it without its box (the `secrets.0` delta withheld). Holding no read secret of G, it reports at
// most sync and its write is `NotHeld`; once the box arrives it reports write and writes.
#[test]
fn a_role_arriving_without_its_box_writes_nothing_until_it_does() {
    let (mut lp, g, tids) = granted(2, &[]);
    lp.peers[0].engine.grant(&g, &tids[1], &grant(Role::Write)).unwrap();
    deliver_without_secrets(&mut lp, 0, 1, g);
    let write = |lp: &mut LocalPeer| {
        let mut m = crate::Mutation::new();
        m.set(g, &osis_base::Ak::new("x:r.0").unwrap(), &osis_base::Value::Int(1)).unwrap();
        lp.peers[1].commit(m)
    };
    assert_eq!(lp.peers[1].engine.core.role_now(&tids[1], &g), Some(Role::Write), "the grant applied at peer 1");
    let r = lp.peers[1].engine.role_on(&g).unwrap();
    assert!(r <= Some(Role::Sync), "{r:?}");
    assert!(matches!(write(&mut lp), Err(crate::Error::NotHeld(t)) if t == g));
    lp.sync_all().unwrap();
    assert_eq!(lp.peers[1].engine.role_on(&g).unwrap(), Some(Role::Write));
    write(&mut lp).unwrap().expect("peer 1 writes once its box arrived");
}

// spec/keys.md §9 (Established): established by its own valid rotation commit: peer 1's rotation G of read
// (epoch s, boxing peers 2 and 4 only) falls invalid, peer 0 lowering 1 to read concurrently;
// peer 4's rotation of read is a valid concurrent epoch beside it. Unaware of the lowering, 2 and 4 re-grant
// each other (re-writing every box G made at s), then 2 removes reader 3: its rotation C removes
// the boxes at s and at 4's concurrent epoch. C must be established wherever it is held, else 4's concurrent epoch stays
// current with its boxes gone, covering 3 by the box rule, and is encrypted under while 3 holds
// it. 4 rotates twice, so its concurrent epoch is newer than s.
#[test]
fn rotation_after_invalid_one_through_regrants() {
    let was = [Some(Role::Admin), Some(Role::Admin), Some(Role::Admin), Some(Role::Read), Some(Role::Admin)];
    let (mut lp, g, tids) = granted(5, &(1..5).map(|i| (i, was[i].unwrap())).collect::<Vec<_>>());
    let others = |lp: &mut LocalPeer| {
        for a in 1..5 {
            for b in 1..5 {
                if a != b {
                    lp.sync(a, b).unwrap();
                }
            }
        }
    };
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Read)), retain: None }).unwrap();
    let read = BTreeSet::from([Role::Read]);
    rotate_leaving_out(&mut lp, 4, g, &read, &[]);
    rotate_leaving_out(&mut lp, 4, g, &read, &[]);
    rotate_leaving_out(&mut lp, 1, g, &read, &[0, 1, 3]);
    others(&mut lp);
    lp.peers[2].engine.grant(&g, &tids[4], &grant(Role::Admin)).unwrap();
    lp.peers[4].engine.grant(&g, &tids[2], &grant(Role::Admin)).unwrap();
    others(&mut lp);
    let before = lp.peers[2].engine.epochs(&g).unwrap().read.current();
    assert_eq!(before.len(), 2, "G's epoch and 4's concurrent epoch current at 2: {before:?}");
    lp.peers[2].engine.lower(&g, &Lowering { holder: tids[3], new: None, retain: None }).unwrap();
    departures_settle(&mut lp, g, was);
}

/// Peer `w`, holding read epoch `s` of `g`, signs F, a forged rotation commit of `s`: `s`'s
/// keyset (listing nothing), history box and `holder`'s box at `s` written again. Returns F's ID.
fn forge_rotation(lp: &mut LocalPeer, w: usize, g: Tid, s: osis_crypto::Epoch, holder: Tid) -> osis_base::CommitId {
    let ids = |lp: &mut LocalPeer| -> BTreeSet<osis_base::CommitId> { lp.commit_ids(w).into_iter().collect() };
    let before = ids(lp);
    lp.peers[w]
        .engine
        .run(|tx| {
            let held = tx.core.epochs(&g).unwrap();
            let ks = osis_keys::keyset(Role::Read, &s, held.read.secret(&s).unwrap(), &Default::default(), &Default::default(), true);
            let state = crate::flows::secrets_in(tx, &g)?;
            let at = ct::Epoch { n: s.n(), nonce: *s.nonce() };
            let key = ct::HistoryKey { role: Role::Read, epoch: at.clone() };
            let bk = ct::BoxKey { holder: osis_base::Weak(holder), role: Role::Read, epoch: at };
            let w = osis_keys::SecretsWrite { history: [(key.clone(), state.history[&key].clone())].into(), boxes: [(bk.clone(), state.boxes[&bk].clone())].into(), ..Default::default() };
            let mut m = Mutation::new();
            crate::flows::put_keysets(&mut m, g, &osis_keys::KeysWrite { keysets: [(Role::Read, ks)].into(), ..Default::default() })?;
            crate::flows::put_secrets(&mut m, g, &w, false)?;
            crate::engine::Engine::commit_tx(tx, m).map(|_| ())
        })
        .unwrap();
    *ids(lp).difference(&before).next().unwrap()
}

// spec/keys.md §6 (names): mint admin A (peer 0) removes reader M (2), rotating read to s (R_s).
// Admin G (1) signs F, a forged rotation commit of s (s's keyset, history box and X's box
// written again), then re-grants admin X (3), whose box record it replaces at s (C). A, holding C
// but not F, removes G, rotating to e (naming R_s); so F is invalid (G lowered concurrently). X
// holds every commit but R_s: e must not be established there (else X, still seeing M as a
// reader, re-seals e to it). Once R_s arrives, e is.
#[test]
fn forged_rotation_withheld_removal() {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin)]);
    let ids = |lp: &mut LocalPeer, i: usize| -> BTreeSet<osis_base::CommitId> { lp.commit_ids(i).into_iter().collect() };
    let before = ids(&mut lp, 0);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let r_s: BTreeSet<_> = ids(&mut lp, 0).difference(&before).copied().collect();
    let s = newest_read(&lp, 0, g).unwrap();
    lp.sync(0, 1).unwrap();
    let f = forge_rotation(&mut lp, 1, g, s, tids[3]);
    let before = ids(&mut lp, 1);
    lp.peers[1].engine.grant(&g, &tids[3], &grant(Role::Admin)).unwrap();
    for pk in lp.packages_for(1, 0).unwrap().into_iter().filter(|p| !before.contains(&p.id)) {
        lp.peers[0].receive(&pk.bytes, pk.blobs).unwrap();
    }
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let e = newest_read(&lp, 0, g).unwrap();
    assert!(e.n() > s.n());
    let mut all = lp.packages_for(0, 3).unwrap();
    all.extend(lp.packages_for(1, 3).unwrap());
    for pk in all.iter().filter(|p| !r_s.contains(&p.id)) {
        let _ = lp.peers[3].receive(&pk.bytes, pk.blobs.clone());
    }
    let at_x = lp.peers[3].engine.epochs(&g).unwrap();
    let rotations = |x: &osis_keys::ThingEpochs, ep: &osis_crypto::Epoch| x.read.get(ep).map(|i| i.rotations.keys().copied().collect::<Vec<_>>()).unwrap_or_default();
    assert!(lp.peers[3].engine.core.ix.commits.contains_key(&f) && rotations(&at_x, &s).is_empty(), "F held, invalid; R_s withheld");
    assert!(!rotations(&at_x, &e).is_empty(), "e's rotation commit applied, valid");
    assert!(at_x.read.secret(&e).is_some());
    assert!(!at_x.read.is_established(&e), "e established at X without R_s, which it names");
    withheld_arrives(&mut lp, 3, g, e, &all, &r_s);
}

/// The commits `withheld` of `all` reach peer `x`: `e` is then current there (names met).
fn withheld_arrives(lp: &mut LocalPeer, x: usize, g: Tid, e: osis_crypto::Epoch, all: &[crate::local_peer::Package], withheld: &BTreeSet<osis_base::CommitId>) {
    for pk in all.iter().filter(|p| withheld.contains(&p.id)) {
        let _ = lp.peers[x].receive(&pk.bytes, pk.blobs.clone());
    }
    assert!(lp.peers[x].engine.epochs(&g).unwrap().read.is_current(&e), "e current once the withheld commits arrive");
}

// spec/keys.md §6 (names): mint admin A (peer 0) removes reader M (2), rotating read to s (R_s).
// Writer W (1, may rotate read) signs F, a forged rotation commit of s, valid. A applies F, then
// removes W, rotating to e (naming R_s). X (3) holds every commit but R_s: e must not be
// established (else X, still seeing M as a reader, re-seals e to it, though both M and W departed
// before e). Once R_s arrives, e is.
#[test]
fn valid_forged_rotation_withheld_removal() {
    let (mut lp, g, tids, r_s, s) = removed_reader();
    lp.sync(0, 1).unwrap();
    let f = forge_rotation(&mut lp, 1, g, s, tids[3]);
    for pk in lp.packages_for(1, 0).unwrap() {
        let _ = lp.peers[0].receive(&pk.bytes, pk.blobs);
    }
    assert!(lp.peers[0].engine.epochs(&g).unwrap().read.get(&s).unwrap().rotations.contains_key(&f), "F valid at A");
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let e = newest_read(&lp, 0, g).unwrap();
    assert!(e.n() > s.n());
    let mut all = lp.packages_for(0, 3).unwrap();
    all.extend(lp.packages_for(1, 3).unwrap());
    for pk in all.iter().filter(|p| !r_s.contains(&p.id)) {
        let _ = lp.peers[3].receive(&pk.bytes, pk.blobs.clone());
    }
    let at_x = lp.peers[3].engine.epochs(&g).unwrap();
    let rotations = |x: &osis_keys::ThingEpochs, ep: &osis_crypto::Epoch| x.read.get(ep).map(|i| i.rotations.keys().copied().collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(rotations(&at_x, &s), vec![f], "F held, valid; R_s withheld");
    assert!(!rotations(&at_x, &e).is_empty(), "e's rotation commit applied, valid");
    assert!(!at_x.read.is_established(&e), "e established at X without R_s, which it names");
    // nor s: its history box (F's copy of R_s's) names R_s as its departing commit
    assert!(!at_x.read.is_established(&s));
    withheld_arrives(&mut lp, 3, g, e, &all, &r_s);
}

/// Peers 0 (mint admin A of `g`), 1 (W, a writer), 2 (M, a reader), 3 (X, an admin), all synced; A
/// then removes M (R_s, rotating read to s). Returns the peers, `g`, the tids, R_s's commits and s
/// (built once, a copy each call).
fn removed_reader() -> (LocalPeer, Tid, Vec<Tid>, BTreeSet<osis_base::CommitId>, osis_crypto::Epoch) {
    let (lp, (g, tids, r_s, s)) = LocalPeer::cached("rotation::tests::removed_reader", || {
        let (mut lp, g, tids) = granted(4, &[(1, Role::Write), (2, Role::Read), (3, Role::Admin)]);
        let before = commit_ids(&mut lp, 0);
        lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
        let r_s: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
        let s = newest_read(&lp, 0, g).unwrap();
        (lp, (g, tids, r_s, s))
    });
    (lp, g, tids, r_s, s)
}

pub(super) fn commit_ids(lp: &mut LocalPeer, i: usize) -> BTreeSet<osis_base::CommitId> {
    lp.commit_ids(i).into_iter().collect()
}

/// Delivers `all` but `withheld` to peer `x`; asserts `e` is not established there (it names a
/// withheld commit), then delivers the rest and asserts it is current.
fn withheld_then_arrives(lp: &mut LocalPeer, x: usize, g: Tid, e: osis_crypto::Epoch, all: &[crate::local_peer::Package], withheld: &BTreeSet<osis_base::CommitId>) {
    for pk in all.iter().filter(|p| !withheld.contains(&p.id)) {
        let _ = lp.peers[x].receive(&pk.bytes, pk.blobs.clone());
    }
    let at_x = lp.peers[x].engine.epochs(&g).unwrap();
    let cands = lp.peers[x].engine.run(|tx| super::reseal_candidates(tx, &g)).unwrap();
    assert!(at_x.read.secret(&e).is_some(), "X holds e's secret");
    assert!(!at_x.read.is_established(&e), "e established at X without R_s; re-seal candidates there: {cands:?}");
    withheld_arrives(lp, x, g, e, all, withheld);
}

// spec/keys.md §6 (names come from the rotator's own timeline, never from another's word):
// writer W (1) saw R_s (M's removal) and rotates read to e1 itself, its history box naming
// nothing and its keyset listing nothing (`list_s`: listing s, with a forged rotation commit F of
// s beside it). At mint admin A e1 is current; A removes W, rotating to e (naming R_s). X (3), withheld
// R_s, must not establish e (it would re-seal e to M, departed before e).
fn writer_rotation_skips(list_s: bool) {
    let (mut lp, g, tids, r_s, s) = removed_reader();
    lp.sync(0, 1).unwrap();
    if list_s {
        forge_rotation(&mut lp, 1, g, s, tids[3]);
    }
    lp.peers[1]
        .engine
        .run(|tx| {
            let held = tx.core.epochs(&g).unwrap();
            let holders = super::recipients(tx, &tx.core.tid(), &g, &[])?;
            let mut m = Mutation::new();
            let secrets = crate::flows::secrets_in(tx, &g)?;
            let mut rot = osis_keys::rotate(&g, &[Role::Read].into(), &held, &secrets, &holders.holders, &osis_keys::Names::default(), &mut *tx.rng).unwrap();
            let r = &rot.rotated[0];
            let list: BTreeSet<osis_crypto::Epoch> = if list_s { [s].into() } else { BTreeSet::new() };
            rot.keys.keysets.insert(Role::Read, osis_keys::keyset(Role::Read, &r.epoch, &r.secret, &list, &rot.names, true));
            crate::flows::put_secrets(&mut m, g, &rot.secrets, false)?;
            crate::flows::put_keysets(&mut m, g, &rot.keys)?;
            crate::engine::Engine::commit_tx(tx, m)?;
            super::record(tx, g, &rot)
        })
        .unwrap();
    for pk in lp.packages_for(1, 0).unwrap() {
        let _ = lp.peers[0].receive(&pk.bytes, pk.blobs);
    }
    let e1 = newest_read(&lp, 0, g).unwrap();
    assert!(e1.n() > s.n(), "W's rotation current at A");
    assert_eq!(lp.peers[0].engine.epochs(&g).unwrap().read.current(), vec![e1]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let e = newest_read(&lp, 0, g).unwrap();
    assert!(e.n() > e1.n());
    let mut all = lp.packages_for(0, 3).unwrap();
    all.extend(lp.packages_for(1, 3).unwrap());
    withheld_then_arrives(&mut lp, 3, g, e, &all, &r_s);
}

#[test]
fn writer_rotation_naming_nothing() {
    writer_rotation_skips(false);
}

#[test]
fn writer_rotation_listing_forged() {
    writer_rotation_skips(true);
}

// spec/keys.md §6 (Names), §9 (Established): an epoch held by snapshot alone: mint admin A (0) removes M (2) by R_s,
// compacts `secrets.0` (a snapshot keying s), then removes W, rotating to e (naming R_s). X (3)
// gets everything but R_s: e must not be established (X sees M as a reader).
#[test]
fn snapshot_keyed_without_removal() {
    let (mut lp, g, tids, r_s, s) = removed_reader();
    let snap = lp.peers[0].engine.snapshot(&g, &osis_base::Ak::new("secrets.0").unwrap()).unwrap();
    assert!(snap.is_some());
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let e = newest_read(&lp, 0, g).unwrap();
    assert!(e.n() > s.n());
    let all = lp.packages_for(0, 3).unwrap();
    withheld_then_arrives(&mut lp, 3, g, e, &all, &r_s);
}

// spec/keys.md §9 (Established: a held valid rotation commit or snapshot keying e):
// admin B (1), removed by A (0) unaware, removes reader C (2), rotating to e, and compacts
// `secrets.0`. Both turn invalid once A's removal arrives; e was established at B by them alone,
// so it is not any more, as at a rebuild (one valid base gone takes its keying with it).
#[test]
fn invalid_snapshot_keys_nothing() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Admin), (2, Role::Read)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.advance(1_000);
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let e = newest_read(&lp, 1, g).unwrap();
    assert!(lp.peers[1].engine.snapshot(&g, &osis_base::Ak::new("secrets.0").unwrap()).unwrap().is_some());
    lp.sync(0, 1).unwrap();
    let est = |lp: &LocalPeer| lp.peers[1].engine.epochs(&g).unwrap().read.is_established(&e);
    assert!(!est(&lp), "e established at B by its invalid rotation and snapshot");
    lp.peers[1].engine.rebuild_index().unwrap();
    assert!(!est(&lp), "after a rebuild");
}

// spec/keys.md §6 (names): A (0) rotates read (R_p), then removes M (2) by R_s. Writer W (1)
// forges F of s. Admin B (4) gets everything but R_p and removes W, rotating to e: it names R_s
// from its own timeline, whatever F says. X (3) gets everything but R_s: e not established.
#[test]
fn rotator_beside_forged_rotation() {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Write), (2, Role::Read), (3, Role::Admin), (4, Role::Admin)]);
    let before = commit_ids(&mut lp, 0);
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read]), &[]);
    let r_p: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    let before = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let r_s: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    let s = newest_read(&lp, 0, g).unwrap();
    lp.sync(0, 1).unwrap();
    forge_rotation(&mut lp, 1, g, s, tids[3]);
    let mut all = lp.packages_for(0, 4).unwrap();
    all.extend(lp.packages_for(1, 4).unwrap());
    for pk in all.iter().filter(|p| !r_p.contains(&p.id)) {
        let _ = lp.peers[4].receive(&pk.bytes, pk.blobs.clone());
    }
    assert_eq!(lp.peers[4].engine.epochs(&g).unwrap().read.current(), vec![s], "s current at B");
    lp.peers[4].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let e = newest_read(&lp, 4, g).unwrap();
    assert!(e.n() > s.n());
    let mut all = lp.packages_for(0, 3).unwrap();
    all.extend(lp.packages_for(1, 3).unwrap());
    all.extend(lp.packages_for(4, 3).unwrap());
    withheld_then_arrives(&mut lp, 3, g, e, &all, &r_s);
}

/// Rotates `rot` of `g` at peer `i`, leaving out the peers `skip` (all of them, the rotator
/// included: an epoch with no box); refused (a rotated role's secret not held), nothing.
pub(super) fn rotate_leaving_out(lp: &mut LocalPeer, i: usize, g: Tid, rot: &BTreeSet<Role>, skip: &[usize]) {
    let skip: Vec<(Tid, Option<Role>)> = skip.iter().map(|j| (lp.peers[*j].engine.tid(), None)).collect();
    let _ = rotate_as(lp, i, g, rot, &skip);
}

/// Syncs everything, then runs rounds of every remaining node's re-seals and rotations until
/// nothing is written, and checks the re-seal invariant (`reseal_candidates`), history adds and
/// that no departed peer holds an epoch a remaining holder encrypts under (`was`: the highest
/// role each peer held; peer 0 is `g`'s mint admin).
fn departures_settle(lp: &mut LocalPeer, g: Tid, was: [Option<Role>; 5]) {
    const N: usize = 5;
    let roles = [Role::Read, Role::Write, Role::Admin];
    let tids: Vec<Tid> = (0..N).map(|i| lp.peers[i].engine.tid()).collect();
    lp.sync_all().unwrap();
    // what the lowerings came to: one by an admin lowered concurrently is invalid
    let mut role = [Some(Role::Admin); N];
    let now: BTreeMap<Tid, Role> = lp.peers[0].engine.core.current_holders(&g).into_iter().map(|(h, r, _)| (h, r)).collect();
    for p in 1..N {
        role[p] = now.get(&tids[p]).copied();
    }
    let stay: Vec<usize> = (0..N).filter(|p| role[*p].is_some()).collect();
    let mut settled = false;
    for round in 0..16 {
        let mut n = 0;
        let concurrent = round % 2 == 1;
        for &p in &stay {
            n += lp.peers[p].engine.upkeep_after_pass(&g).unwrap().commits.len();
            n += lp.peers[p].engine.ensure_rotated(&g).unwrap().0.commits.len();
            if !concurrent {
                lp.sync_all().unwrap();
            }
        }
        lp.sync_all().unwrap();
        if n == 0 {
            settled = true;
            break;
        }
    }
    assert!(settled, "no fixpoint in 16 rounds");
    for r in roles {
        let ep = |p: usize| lp.peers[p].engine.epochs(&g).unwrap().role(r).clone();
        // peer 0, G's mint admin, holds every role and is never lowered
        let at0 = ep(0).current();
        for &p in &stay {
            let e = ep(p);
            let c = e.current();
            // peer 0's rotations are all valid: an epoch current elsewhere and unestablished
            // there is an invalid rotation's (a lowered admin's own, made unaware)
            assert!(c.iter().all(|x| ep(0).is_established(x)), "{r:?}: peer {p} counts current {c:?}, peer 0 establishes not all");
            assert_eq!(c, at0, "{r:?}: peers 0 and {p} count different current epochs (roles {role:?})");
        }
        for e in &at0 {
            // re-sealed by a node that may rotate `r`; an epoch only non-rotators hold is a concurrent
            // epoch the merge supersedes, or the lockout a removal ends (notes/keys.md, Lockouts)
            let any = stay.iter().any(|&p| role[p] >= Some(r.max(Role::Write)) && ep(p).secret(e).is_some());
            let lacking: Vec<usize> = stay.iter().copied().filter(|h| role[*h] >= Some(r) && ep(*h).secret(e).is_none()).collect();
            assert!(!any || lacking.is_empty(), "{r:?} holders {lacking:?} lack current epoch {e:?} another node holds");
            // history adds: every holder of `e` holds every earlier superseded established
            // secret any holder of `e` holds (spec/keys.md §13, History add)
            let at_e: Vec<usize> = stay.iter().copied().filter(|h| role[*h] >= Some(r) && ep(*h).secret(e).is_some()).collect();
            for &p in &at_e {
                let ex = ep(p);
                for (x, _) in ex.held_established().filter(|(x, _)| x.n() < e.n() && !ex.is_current(x)) {
                    let missing: Vec<usize> = at_e.iter().copied().filter(|h| ep(*h).secret(&x).is_none()).collect();
                    assert!(missing.is_empty(), "{r:?} holders {missing:?} of current {e:?} lack earlier {x:?} peer {p} holds");
                }
            }
        }
        // what the remaining holders encrypt under: a concurrent epoch boxed to a departed peer by a
        // rotation unaware of its departure may stay current beside it, never newest
        for h in stay.iter().copied().filter(|h| role[*h] >= Some(r)) {
            let Some(e) = ep(h).newest_held().map(|x| x.0) else { continue };
            for d in (0..N).filter(|d| was[*d] >= Some(r) && role[*d] < Some(r)) {
                assert!(ep(d).reading_secret(&e).is_none(), "peer {d}, {:?} now, holds {r:?} epoch {e:?} peer {h} encrypts under", role[d]);
            }
        }
    }
}


// spec/permissions.md §2.3 (finalize), spec/keys.md §4 (rotating needs only the role to rotate), §7 (History box): mint admin A (0) rotates write leaving out admin X (2), then sets an
// `until` on writer D's (1) grant. Past it, X finalizes D with the rotation although it lacks the
// current write secret: that epoch is superseded unread, and A, holding it, adds it to X's
// epoch's history, so X reads what went under it.
#[test]
fn finalize_without_secret_rotates_history_added() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Admin)]);
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Write]), &[2]);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    let timed = ct::Grant { until: Some(until), ..grant(Role::Write) };
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(timed), retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[2].clock.advance(1_000);
    let lacked = {
        let e = lp.peers[2].engine.epochs(&g).unwrap();
        assert!(e.write.newest_held().is_none(), "X lacks write");
        e.write.current()[0]
    };
    let me = tids[2];
    assert!(!lp.peers[2].engine.run(|tx| Ok(crate::flows::grants::finalizable(tx.core, &me, &g))).unwrap().is_empty(), "X may finalize D");
    let (done, blocked) = lp.peers[2].engine.ensure_rotated(&g).unwrap();
    assert_eq!(done.commits.len(), 1, "X finalized D with the rotation: {:?}", done.commits);
    assert!(blocked.is_empty(), "{blocked:?}");
    let e = lp.peers[2].engine.epochs(&g).unwrap();
    assert!(e.write.newest_held().is_some() && !e.write.is_current(&lacked), "the lacked epoch is superseded");
    assert!(e.write.secret(&lacked).is_none());
    lp.sync(2, 0).unwrap();
    assert!(!lp.peers[0].engine.upkeep_after_pass(&g).unwrap().commits.is_empty(), "A adds the superseded secret to X's history");
    lp.sync(0, 2).unwrap();
    assert!(lp.peers[2].engine.epochs(&g).unwrap().write.secret(&lacked).is_some(), "X holds it by history");
}

// spec/permissions.md §2.3 (Finalize: it carries the rotation where its writer can make it now),
// spec/sync-store.md §3 (Steps: its claim epoch the newest current read epoch it holds),
// spec/crypto.md §4 (Who wraps under what: a node holding no current secret logs nothing): mint admin A (0) rotates read leaving out
// writer W (1), so W holds no current read secret, then sets an `until` on sync holder S's (2)
// grant. Past it, W's pass end finalizes S alone: a sync rotation W cannot make in it (no claim
// epoch, nothing to wrap under) waits, the departure uncovered; W, stranded on read, then
// rotates read and sync (spec/keys.md §13 Before encrypting, stranded), which covers it. Fails if
// the finalize tries the rotation anyway (`NoEpoch(Read)`).
#[test]
fn a_finalize_rotates_only_what_its_writer_can_wrap() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Sync)]);
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read]), &[1]);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    let timed = ct::Grant { until: Some(until), ..grant(Role::Sync) };
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: Some(timed), retain: None }).unwrap();
    lp.sync_all().unwrap();
    assert!(lp.peers[1].engine.epochs(&g).unwrap().read.newest_held().is_none(), "W holds no current read secret");
    let sync_before = lp.peers[1].engine.epochs(&g).unwrap().sync.current();
    lp.peers[1].clock.advance(1_000);
    let done = lp.peers[1].engine.upkeep_after_pass(&g).unwrap();
    assert_eq!(done.commits.len(), 2, "W finalizes S alone, then rotates");
    let fin = lp.peers[1].engine.header(&done.commits[0]).unwrap();
    assert!(fin.aspect_index(&g, "keys.0").is_none(), "the finalize carries no rotation");
    assert!(lp.peers[1].engine.core.key_holders(&g).iter().all(|h| h.0 != tids[2]), "S is no holder at W");
    lp.sync(1, 0).unwrap();
    lp.peers[0].engine.upkeep_after_pass(&g).unwrap();
    lp.sync_all().unwrap();
    lp.peers[1].engine.ensure_rotated(&g).unwrap();
    lp.sync_all().unwrap();
    let e = lp.peers[1].engine.epochs(&g).unwrap();
    let s = lp.peers[2].engine.epochs(&g).unwrap();
    assert!(e.read.newest_held().is_some(), "W re-sealed");
    for x in e.sync.current() {
        assert!(!sync_before.contains(&x) && s.sync.secret(&x).is_none(), "S's departure covered: S lacks current sync epoch {x:?}");
    }
}

// spec/keys.md §16 (Retain: a default set later changes no ending before it): A grants
// reader X a timed read while G's default retains, so the grant carries retain; A then sets the
// default to erase. Past the `until`, the ending still says retain: in the timeline every node
// reads (the way a lost copy hangs on) and in A's finalize.
#[test]
fn a_later_default_changes_no_timed_ending() {
    let (mut lp, g, tids) = granted(2, &[]);
    let set_default = |lp: &mut LocalPeer, retain: bool| {
        let mut m = Mutation::new();
        m.set(g, &ct::RETENTION, &ct::RetentionSetting { retain, ..Default::default() }).unwrap();
        lp.peers[0].engine.commit(m).unwrap();
    };
    set_default(&mut lp, true);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    let retain = lp.peers[0].engine.retains_by_default(&g);
    assert!(retain, "the default when written");
    lp.peers[0].engine.grant(&g, &tids[1], &ct::Grant { until: Some(until), retain, ..grant(Role::Read) }).unwrap();
    set_default(&mut lp, false);
    lp.sync_all().unwrap();
    assert!(!lp.peers[1].engine.retains_by_default(&g), "the default is erase now");
    for p in 0..2 {
        lp.peers[p].clock.advance(1_000);
    }
    let ts = osis_base::Ts::make(lp.peers[1].engine.wall(), 0).unwrap();
    let ended = lp.peers[1].engine.core.timelines().get(&g).unwrap().ended(&g, ts);
    assert!(ended[&tids[1]].0, "the ending says retain, as written");
    let me = tids[0];
    let fin = lp.peers[0].engine.run(|tx| Ok(crate::flows::grants::finalizable(tx.core, &me, &g))).unwrap();
    assert_eq!(fin.iter().map(|x| (x.0, x.2)).collect::<Vec<_>>(), [(tids[1], true)], "A's finalize says retain");
}

// spec/permissions.md §2.2 (a removal saying retain), §2.3 (Finalize), spec/validity.md §1.4: a
// finalize saying retain (its value `until` 0) is a finalize, no lowering: it puts nothing in
// question, so the content its holder wrote while the grant gave write stays valid.
#[test]
fn a_finalize_saying_retain_keeps_what_its_holder_wrote() {
    let (mut lp, g, tids) = granted(2, &[]);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    lp.peers[0].engine.grant(&g, &tids[1], &ct::Grant { until: Some(until), retain: true, ..grant(Role::Write) }).unwrap();
    lp.sync_all().unwrap();
    let ak = osis_base::Ak::new("t:reg.0").unwrap();
    let mut m = Mutation::new();
    m.set(g, &ak, &osis_base::Value::Int(1)).unwrap();
    let w = lp.peers[1].commit(m).unwrap().unwrap();
    lp.sync_all().unwrap();
    lp.peers[0].clock.advance(1_000);
    let fin = lp.peers[0].engine.ensure_rotated(&g).unwrap().0.commits;
    assert!(!fin.is_empty(), "A finalizes D");
    assert!(lp.peers[0].engine.core.key_holders(&g).iter().all(|h| h.0 != tids[1]), "D finalized at A");
    assert_eq!(lp.peers[0].engine.body_valid(&w, &g, &ak), Some(true), "D's write before its `until` stands");
}

/// The rotations every peer of `lp` makes on `g` per round (`ensure_rotated` at each, then a
/// sync), until a round makes none.
pub(super) fn rounds_to_settle(lp: &mut LocalPeer, g: Tid) -> Vec<usize> {
    let mut out = Vec::new();
    loop {
        // what is due at once, then what a complete pass decides
        let n: usize = (0..lp.peers.len()).map(|p| lp.peers[p].engine.ensure_rotated(&g).unwrap().0.commits.len() + lp.peers[p].engine.upkeep_rotations(&g).unwrap().commits.len()).sum();
        lp.sync_all().unwrap();
        out.push(n);
        if n == 0 || out.len() > 8 {
            return out;
        }
    }
}

// spec/keys.md §10 (Covers), §1 (Concurrent epochs stand): a later finalize of one grant takes its holder below the role as the first does, by its rotation commit's mark: rotators removing one holder at
// once each rotate, and only the first removal in order lowers it. Each removal's rotation covers
// the departure wherever the others arrive, so the concurrent epochs stand and nothing more is due. Writer
// D's grant ends and four rotators (two admins, two writers) finalize it before any sync; two
// admins lower writer D to read before any sync.
#[test]
fn concurrent_removals_make_concurrent_epochs_once() {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Admin), (2, Role::Write), (3, Role::Write), (4, Role::Write)]);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[4], new: Some(ct::Grant { until: Some(until), ..grant(Role::Write) }), retain: None }).unwrap();
    lp.sync_all().unwrap();
    assert_eq!(rounds_to_settle(&mut lp, g), vec![0], "settled before the end");
    for p in 0..5 {
        lp.peers[p].clock.advance(1_000);
    }
    for p in 0..4 {
        assert_eq!(lp.peers[p].engine.ensure_rotated(&g).unwrap().0.commits.len(), 1, "peer {p} finalizes D with its rotation");
    }
    lp.sync_all().unwrap();
    concurrent_epochs_stand(&mut lp, g, &[Role::Read, Role::Write], 4, "four finalizes");
    for p in 0..4 {
        assert!(lp.peers[p].engine.ensure_rotated(&g).unwrap().1.is_empty(), "peer {p}: covered");
    }

    let (mut lp, g, tids) = granted(3, &[(1, Role::Admin), (2, Role::Write)]);
    for p in 0..2 {
        lp.peers[p].engine.lower(&g, &Lowering { holder: tids[2], new: Some(grant(Role::Read)), retain: None }).unwrap();
    }
    lp.sync_all().unwrap();
    concurrent_epochs_stand(&mut lp, g, &[Role::Write], 2, "two lowerings");
}

// spec/keys.md §1 (Concurrent epochs stand): the churn guard: no rotation answers concurrent epochs, so none makes more: five rotators rotate G's write at once, and the epochs reach the nodes in
// different subsets, a complete pass ending at every node after each round. No node rotates for
// concurrent epochs, whatever it holds of them: five, no further commit, each rotator holding every concurrent epoch.
#[test]
fn partial_views_rotate_nothing_for_concurrent_epochs() {
    let (mut lp, g, _) = granted(5, &[(1, Role::Write), (2, Role::Write), (3, Role::Write), (4, Role::Write)]);
    for p in 0..5 {
        rotate_leaving_out(&mut lp, p, g, &[Role::Write].into(), &[]);
    }
    let rounds: [&[(usize, usize)]; 3] = [&[(1, 0), (2, 3), (4, 3)], &[(3, 1), (0, 4), (2, 0)], &[(4, 2), (3, 0)]];
    let mut made = [0; 5];
    for round in rounds {
        for (from, to) in round {
            lp.sync(*from, *to).unwrap();
        }
        for (p, m) in made.iter_mut().enumerate() {
            *m += lp.peers[p].engine.ensure_rotated(&g).unwrap().0.commits.len() + lp.peers[p].engine.upkeep_rotations(&g).unwrap().commits.len();
        }
    }
    assert_eq!(made, [0; 5], "nothing rotates for concurrent epochs");
    lp.sync_all().unwrap();
    concurrent_epochs_stand(&mut lp, g, &[Role::Write], 5, "five concurrent epochs");
}

/// Peers `0..n` of `lp`, each the rotator of one of `n` current epochs of each of `roles`
/// of `g`, all held alike: nothing is due at any peer, and each holds every concurrent epoch's secret (each
/// rotation boxed every holder).
fn concurrent_epochs_stand(lp: &mut LocalPeer, g: Tid, roles: &[Role], n: usize, what: &str) {
    for r in roles {
        assert_eq!(lp.peers[0].engine.epochs(&g).unwrap().role(*r).current().len(), n, "{what}: {r:?} concurrent epochs");
    }
    assert_eq!(rounds_to_settle(lp, g), vec![0], "{what}: nothing due");
    for p in 0..n {
        let e = lp.peers[p].engine.epochs(&g).unwrap();
        for r in roles {
            let cur = e.role(*r).current();
            assert!(cur.len() == n && cur.iter().all(|c| e.role(*r).secret(c).is_some()), "{what}: peer {p} {r:?} holds every concurrent epoch: {cur:?}");
        }
    }
}

// spec/keys.md §6 (Met): a name is met when its commit is applied with every entry it resets known,
// spec/permissions.md §2: mint admin A (0) sets an `until` on writer D's (1) grant (U); past it, A
// finalizes D, rotating to e (its departs mark). X (2, an admin) holds the finalize but not U, the
// write it ends: there the finalize applies nothing and D is still a writer, so e must not be
// established, nor re-sealed to D. Once U arrives, e is.
#[test]
fn finalize_without_its_until_unmet() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Admin)]);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    let timed = ct::Grant { until: Some(until), ..grant(Role::Write) };
    let u: BTreeSet<_> = lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(timed), retain: None }).unwrap().commits.into_iter().collect();
    lp.peers[0].clock.advance(1_000);
    lp.peers[0].engine.ensure_rotated(&g).unwrap();
    assert!(lp.peers[0].engine.core.key_holders(&g).iter().all(|h| h.0 != tids[1]), "D finalized at A");
    let e = newest_read(&lp, 0, g).unwrap();
    let all = lp.packages_for(0, 2).unwrap();
    for pk in all.iter().filter(|p| !u.contains(&p.id)) {
        let _ = lp.peers[2].receive(&pk.bytes, pk.blobs.clone());
    }
    assert!(lp.peers[2].engine.core.key_holders(&g).iter().any(|h| h.0 == tids[1]), "D still a writer at X");
    let at_x = lp.peers[2].engine.epochs(&g).unwrap();
    assert!(at_x.read.secret(&e).is_some(), "X holds e's secret");
    assert!(!at_x.read.is_established(&e), "e established at X, where its finalize applies nothing");
    lp.peers[2].engine.upkeep_after_pass(&g).unwrap();
    let to_d = ct::BoxKey { holder: osis_base::Weak(tids[1]), role: Role::Read, epoch: osis_keys::aspects::to_schema(&e) };
    let at_x = lp.peers[2].engine.run(|tx| crate::flows::secrets_in(tx, &g)).unwrap();
    assert!(!at_x.boxes.contains_key(&to_d), "X re-sealed e to D");
    withheld_arrives(&mut lp, 2, g, e, &all, &u);
    assert!(lp.peers[2].engine.core.key_holders(&g).iter().all(|h| h.0 != tids[1]), "D finalized at X");
}

// spec/permissions.md §2 (a commit's grant writes apply together), spec/keys.md §6 (Names): a name
// covers its commit's departures: mint admin A (0) sets an `until` on writers D1 (3) and D2 (4); past
// it, admin B (1) finalizes both in one commit F. Admin X (2) holds F and D2's `until` but not
// D1's. Were F's write on D2 to apply alone there, X's rotation would name F while boxing D1, and
// A, holding everything, would take that epoch as covering D1's departure.
#[test]
fn finalize_applies_whole_or_not() {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Admin), (2, Role::Admin), (3, Role::Write), (4, Role::Write)]);
    let timed = ct::Grant { until: Some(Time(lp.peers[0].engine.core.now().0 + 100)), ..grant(Role::Write) };
    let mut u1 = BTreeSet::new();
    for d in [3, 4] {
        let c = lp.peers[0].engine.lower(&g, &Lowering { holder: tids[d], new: Some(timed.clone()), retain: None }).unwrap().commits;
        if d == 3 {
            u1.extend(c);
        }
    }
    lp.sync(0, 1).unwrap();
    lp.peers[1].clock.advance(1_000);
    lp.peers[1].engine.ensure_rotated(&g).unwrap();
    assert!(lp.peers[1].engine.core.key_holders(&g).iter().all(|h| h.0 != tids[3] && h.0 != tids[4]), "D1, D2 finalized at B");
    let mut all = lp.packages_for(0, 2).unwrap();
    all.extend(lp.packages_for(1, 2).unwrap());
    for pk in all.iter().filter(|p| !u1.contains(&p.id)) {
        let _ = lp.peers[2].receive(&pk.bytes, pk.blobs.clone());
    }
    let _ = lp.peers[2].engine.ensure_rotated(&g);
    lp.sync_all().unwrap();
    let _ = lp.peers[0].engine.ensure_rotated(&g);
    let state = lp.peers[0].engine.run(|tx| crate::flows::secrets_in(tx, &g)).unwrap();
    let epochs_d = lp.peers[3].engine.core.epochs(&tids[3]).unwrap();
    let mut got = lp.peers[3].engine.epochs(&g).map(std::sync::Arc::unwrap_or_clone).unwrap_or_default();
    let _ = osis_keys::ingest(&g, &state, &osis_keys::Opener { holder: tids[3], epochs: &epochs_d }, &mut got, None);
    for e in lp.peers[0].engine.epochs(&g).unwrap().read.current() {
        assert!(got.read.reading_secret(&e).is_none(), "D1 opens read epoch {e:?}, current at A");
    }
}

// spec/keys.md §6 (Met): a name is met when its commit is applied: its grant write on the name's
// thing held: mint admin A (0) removes reader M (2) (R_s), then rotates read to e (naming R_s). X
// (3, an admin) holds R_s without its `roles.0` delta on G (a copy of some parts: a certificate copy or
// another unit's parts), so it still sees M as a reader: e must not be established there.
// Once R_s arrives whole, e is.
#[test]
fn named_commit_without_its_grant_write_unmet() {
    let (mut lp, g, tids, r_s, _) = removed_reader();
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read]), &[]);
    let e = newest_read(&lp, 0, g).unwrap();
    let all = lp.packages_for(0, 3).unwrap();
    for pk in all.clone() {
        let bytes = if r_s.contains(&pk.id) {
            let b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
            osis_commit::rewrite(&b, |ai| b.header.aspects.get(ai).is_some_and(|a| a.tid == g && a.ak.as_str() == "roles.0")).encode()
        } else {
            pk.bytes.clone()
        };
        let _ = lp.peers[3].receive(&bytes, pk.blobs.clone());
    }
    assert!(r_s.iter().all(|c| lp.peers[3].engine.core.ix.commits.contains_key(c)), "R_s held");
    assert!(lp.peers[3].engine.core.role_now(&tids[2], &g).is_some(), "M still a reader at X");
    let at_x = lp.peers[3].engine.epochs(&g).unwrap();
    let cands = lp.peers[3].engine.run(|tx| super::reseal_candidates(tx, &g)).unwrap();
    assert!(at_x.read.secret(&e).is_some(), "X holds e's secret");
    assert!(!at_x.read.is_established(&e), "e established at X, which sees M a reader; re-seal candidates: {cands:?}");
    withheld_arrives(&mut lp, 3, g, e, &all, &r_s);
}

// spec/keys.md §6 (names: every commit whose lowering's audit dropped a grant write on the
// thing, named by the thing the lowering is on): G's mint admin is actor O (peer 0's); W (1) an
// admin of O grants D (2) read on G through the record chain (C). Mint admin A lowers W to write on
// O, not having received C (its frontier misses it), so C is audited away; A then gets C and
// rotates G's read to e (and its write): no grant write on G departs anyone, and O's read keyset is unchanged, so
// only the audit names W's lowering. X (3, G's admin) holds C but not the lowering: e must not
// be established there (X sees D a reader and would re-seal e to it). Once it arrives, e is.
#[test]
fn audit_dropped_grant_named() {
    let mut lp = synced(4);
    let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
    let o = sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&o, &tids[1], &grant(Role::Admin)).unwrap();
    let mut m = Mutation::new();
    let g = lp.peers[0].engine.new_thing(&mut m, o);
    lp.peers[0].commit(m).unwrap();
    lp.hold(g);
    lp.peers[0].engine.set_actor(&g, true).unwrap();
    lp.peers[0].engine.grant(&g, &tids[3], &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    let before = commit_ids(&mut lp, 1);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    let c: BTreeSet<_> = commit_ids(&mut lp, 1).difference(&before).copied().collect();
    lp.advance(1_000);
    let before = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&o, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    let dem: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    lp.sync(1, 0).unwrap();
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "C audited away at A");
    // write with read: A writes G only through O, shown at write by a keyset of write
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read, Role::Write]), &[]);
    let e = newest_read(&lp, 0, g).unwrap();
    let mut all = lp.packages_for(0, 3).unwrap();
    all.extend(lp.packages_for(1, 3).unwrap());
    // X gets C after the lowering's `ts`
    lp.peers[3].clock.advance(1_000);
    for pk in all.iter().filter(|p| !dem.contains(&p.id)) {
        let _ = lp.peers[3].receive(&pk.bytes, pk.blobs.clone());
    }
    assert!(c.iter().all(|x| lp.peers[3].engine.core.ix.commits.contains_key(x)));
    assert!(lp.peers[3].engine.core.role_now(&tids[2], &g).is_some(), "X sees D a reader");
    withheld_then_arrives(&mut lp, 3, g, e, &all, &dem);
}

// spec/keys.md §10 (Covers: every void tail write named, an audit drop included): A removes D
// from G (rotation e1 names that removal); W, an admin of G's mint admin O, grants D read on G
// again, boxing it at e1; A lowers W on O without that grant, so the audit drops it. The drop
// is a tail write giving D read that e1 does not name void: A must rotate before encrypting
// under e1, which D holds. G's tid drawn below O's and above it: the drop is named on O, the
// removal on G, so either sorts first by thing.
#[test]
fn newest_event_names_departure() {
    for g_below in [false, true] {
        let mut lp = LocalPeer::new(3, 0, Time(1_700_000_000_000)).unwrap();
        lp.sync_all().unwrap();
        let tids: Vec<Tid> = (0..3).map(|i| lp.peers[i].engine.tid()).collect();
        let o = sealable_actor(&mut lp, 0);
        lp.peers[0].engine.grant(&o, &tids[1], &grant(Role::Admin)).unwrap();
        let (g, m) = loop {
            let mut m = Mutation::new();
            let g = lp.peers[0].engine.new_thing(&mut m, o);
            if (g < o) == g_below {
                break (g, m);
            }
        };
        lp.peers[0].commit(m).unwrap();
        lp.hold(g);
        lp.peers[0].engine.set_actor(&g, true).unwrap();
        lp.peers[0].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
        lp.sync_all().unwrap();
        let e1 = newest_read(&lp, 0, g).unwrap();
        lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
        lp.sync(1, 2).unwrap();
        assert!(lp.peers[2].engine.epochs(&g).is_some_and(|x| x.read.secret(&e1).is_some()), "G below O {g_below}: D holds e1");
        // ordered after the re-grant, whose author it has not seen: audited, not plain invalid
        lp.peers[0].clock.advance(5_000);
        lp.peers[0].engine.lower(&o, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
        lp.sync(1, 0).unwrap();
        assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "G below O {g_below}: the re-grant audited away at A");
        assert_eq!(newest_read(&lp, 0, g), Some(e1), "G below O {g_below}");
        let _ = lp.peers[0].engine.ensure_rotated(&g).unwrap();
        assert_ne!(newest_read(&lp, 0, g), Some(e1), "G below O {g_below}: e1 names only the earlier removal");
    }
}

/// Delivers what peer `from` sends peer `to` in a sync (its record blobs, then its packages) but
/// the packages in `skip`, again while what `to` syncs grows.
pub(super) fn send_skipping(lp: &mut LocalPeer, from: usize, to: usize, skip: &BTreeSet<osis_base::CommitId>) {
    let mut seen = crate::local_peer::Synced::new();
    loop {
        let synced = lp.synced(to).unwrap();
        if !crate::local_peer::join(&mut seen, &synced) {
            return;
        }
        lp.send_records(from, to, &synced).unwrap();
        for pk in lp.packages_under(from, &synced).unwrap().iter().filter(|p| !skip.contains(&p.id)) {
            let _ = lp.peers[to].receive(&pk.bytes, pk.blobs.clone());
        }
    }
}

/// What a party holding `epochs` of holder `m` opens of `a`'s epochs from peer `i`'s
/// `secrets.0` state of `a`: its boxes to `m`, then the history boxes they open.
pub(super) fn opens_through(lp: &mut LocalPeer, i: usize, a: Tid, m: Tid, epochs: &osis_keys::ThingEpochs) -> osis_keys::ThingEpochs {
    let state = lp.peers[i].engine.run(|tx| crate::flows::secrets_in(tx, &a)).unwrap();
    let mut got = osis_keys::ThingEpochs::default();
    osis_keys::ingest(&a, &state, &osis_keys::Opener { holder: m, epochs }, &mut got, None).unwrap();
    got
}

// spec/keys.md §10 (Covers), §6 (Names), study C2: concurrent epoch re-seal: a1 grants D read; a2
// rotates A twice, to e1, before reading the grant (no box for D); a1, not holding e1, removes D
// (its own rotation makes an epoch concurrent with e1, one n lower, so a1 takes e1 as newest). e1 holds no box for D but its
// rotator never knew of the removal, so it covers nothing: a1 rotates before encrypting. a2 then
// reads the grant but not the removal and re-seals D at e1: D opens e1, never the epoch a1
// encrypts under.
#[test]
fn concurrent_epoch_reseal() {
    let read = BTreeSet::from([Role::Read]);
    let (mut lp, a, tids) = granted(3, &[(1, Role::Admin)]);
    lp.peers[0].engine.grant(&a, &tids[2], &grant(Role::Read)).unwrap();
    rotate_leaving_out(&mut lp, 1, a, &read, &[]);
    rotate_leaving_out(&mut lp, 1, a, &read, &[]);
    let e1 = newest_read(&lp, 1, a).unwrap();
    send_skipping(&mut lp, 0, 2, &BTreeSet::new());
    let start = held_by(&lp, 2, &[a]);
    let before = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&a, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let removal: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    send_skipping(&mut lp, 1, 0, &BTreeSet::new());
    assert_eq!(lp.peers[0].engine.epochs(&a).unwrap().read.current().len(), 2, "e1 is concurrent with a1's removal");
    assert_eq!(newest_read(&lp, 0, a), Some(e1), "a1 takes e1 as newest");
    assert!(blocked_at(&mut lp, 0, a).contains(&Role::Read), "e1 does not name the removal");
    let _ = lp.peers[0].engine.ensure_rotated(&a).unwrap();
    let w = newest_read(&lp, 0, a).unwrap();
    assert_ne!(w, e1, "a1 rotated");
    send_skipping(&mut lp, 0, 1, &removal);
    lp.peers[1].engine.upkeep_after_pass(&a).unwrap();
    assert!(openable(&mut lp, 1, &[a], tids[2], start.clone()).contains(&(a, Role::Read, e1)), "a2 re-sealed D at e1");
    assert!(!openable(&mut lp, 1, &[a], tids[2], start).contains(&(a, Role::Read, w)), "D opens the epoch a1 writes under");
}

/// Peers: 0 a hostile admin of G, 1 an honest admin, 2 a writer who stays, 3 a reader removed by 0's
/// rotation, whose parts on `bad` do not decode, or never come (`leave_out`). What each then holds, and
/// what the honest admin's own rotation gives.
fn removal_with(bad: &[&str], leave_out: bool) -> Vec<String> {
    let (mut lp, g, ids) = granted(4, &[(1, Role::Admin), (2, Role::Write), (3, Role::Read)]);
    let before: BTreeSet<_> = lp.peers[0].engine.commit_ids().into_iter().collect();
    lp.advance(1000);
    lp.peers[0].engine.core.faults.forged.clear();
    lp.peers[0].engine.core.faults.skip_writer_rules = true;
    lp.peers[0].engine.core.faults.forge_bad = bad.iter().map(|a| (g, osis_base::Ak::new(*a).unwrap())).collect();
    lp.peers[0].engine.lower(&g, &Lowering { holder: ids[3], new: None, retain: None }).unwrap();
    lp.peers[0].engine.core.faults.forge_bad = Default::default();
    lp.peers[0].engine.core.faults.skip_writer_rules = false;
    // what the lowering built, as sent: the rotation's parts on `bad` do not decode
    let forged = std::mem::take(&mut lp.peers[0].engine.core.faults.forged);
    assert!(forged.values().any(|f| osis_commit::CommitBlob::decode(f).unwrap().header.aspects.iter().any(|a| bad.contains(&a.ak.as_str()))));
    for i in [1, 2, 3] {
        for pk in lp.packages_for(0, i).unwrap() {
            if before.contains(&pk.id) {
                continue;
            }
            // the hostile admin sends its forged commit whole
            let bytes = match (forged.get(&pk.id), leave_out) {
                (Some(f), true) => {
                    let b = osis_commit::CommitBlob::decode(f).unwrap();
                    osis_commit::rewrite(&b, |ai| bad.contains(&b.header.aspects[ai].ak.as_str())).encode()
                }
                (Some(f), false) => f.clone(),
                (None, _) => pk.bytes.clone(),
            };
            assert!(matches!(lp.peers[i].receive(&bytes, pk.blobs.clone()).unwrap(), crate::Ingested::Applied(_)));
        }
    }
    let mut out = Vec::new();
    for i in [1, 2, 3] {
        assert!(lp.peers[i].engine.pending().is_empty(), "{i}");
        assert!(!lp.peers[i].engine.roster(&g).contains_key(&ids[3]), "{i}: the removal stands");
        out.push(format!("{i}: {} secrets", lp.peers[i].engine.opening_secrets_of(&g).len()));
    }
    lp.advance(1000);
    assert!(lp.peers[1].engine.ensure_rotated(&g).unwrap().1.is_empty());
    for i in [2, 3] {
        for pk in lp.packages_for(1, i).unwrap() {
            let _ = lp.peers[i].receive(&pk.bytes, pk.blobs.clone());
        }
    }
    let fresh = newest_read(&lp, 1, g);
    assert_eq!(newest_read(&lp, 2, g), fresh, "the writer is boxed again");
    assert_ne!(newest_read(&lp, 3, g), fresh, "the removed reader is left out");
    out
}

// spec/commits.md §4, spec/keys.md §13 Rotation duties: a part of a role commit that hashes and does not decode
// is as one that never came: the removal in it stands, nothing is stuck, and any other admin's rotation
// gives what the hostile one's did not.
#[test]
fn bad_rotation_parts_read_as_missing() {
    for bad in [&["secrets.0"][..], &["keys.0"], &["secrets.0", "keys.0"]] {
        assert_eq!(removal_with(bad, false), removal_with(bad, true), "{bad:?}");
    }
}

// spec/keys.md §6 Met, spec/permissions.md §2.3 (finalize; ends a superseded write and applies nothing): mint admin A (0)
// sets an `until` on writers D1 (2) and D2 (3), then renews D2 before it; admin B (1), not holding
// the renewal, finalizes both past it, rotating to e. Where the renewal is held, the finalize's
// write on D2 ends a write already superseded and applies nothing, yet the finalize is held whole,
// so its name is met: e is established everywhere and nobody stays blocked under G.
#[test]
fn finalize_beside_renewal_settles() {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Admin), (2, Role::Write), (3, Role::Write)]);
    let timed = ct::Grant { until: Some(Time(lp.peers[0].engine.core.now().0 + 100)), ..grant(Role::Write) };
    for d in [2, 3] {
        lp.peers[0].engine.lower(&g, &Lowering { holder: tids[d], new: Some(timed.clone()), retain: None }).unwrap();
    }
    lp.sync_all().unwrap();
    lp.peers[0].engine.grant(&g, &tids[3], &grant(Role::Write)).unwrap();
    lp.peers[1].clock.advance(1_000);
    lp.peers[1].engine.ensure_rotated(&g).unwrap();
    for _ in 0..3 {
        lp.sync_all().unwrap();
        for i in 0..4 {
            lp.peers[i].clock.advance(1_000);
            let _ = lp.peers[i].engine.ensure_rotated(&g);
            let _ = lp.peers[i].engine.upkeep_after_pass(&g);
        }
    }
    lp.sync_all().unwrap();
    for i in [0, 1] {
        assert!(blocked_at(&mut lp, i, g).is_empty(), "peer {i} blocked under G");
    }
}

// As `finalize_beside_renewal_settles` with D2 alone: e, established everywhere,
// leaves out D2, which A sees renewed and re-seals, so D2 holds a current secret of G.
#[test]
fn renewed_holder_resealed() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Admin), (2, Role::Write)]);
    let timed = ct::Grant { until: Some(Time(lp.peers[0].engine.core.now().0 + 100)), ..grant(Role::Write) };
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: Some(timed), retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[0].engine.grant(&g, &tids[2], &grant(Role::Write)).unwrap();
    lp.peers[1].clock.advance(1_000);
    lp.peers[1].engine.ensure_rotated(&g).unwrap();
    for _ in 0..3 {
        lp.sync_all().unwrap();
        for i in 0..3 {
            lp.peers[i].clock.advance(1_000);
            let _ = lp.peers[i].engine.ensure_rotated(&g);
            let _ = lp.peers[i].engine.upkeep_after_pass(&g);
        }
    }
    lp.sync_all().unwrap();
    assert!(lp.peers[2].engine.core.key_holders(&g).iter().any(|h| h.0 == tids[2]), "D2 renewed");
    let at_d = lp.peers[2].engine.epochs(&g).unwrap();
    assert!(at_d.read.newest_held().is_some() && at_d.write.newest_held().is_some(), "D2 holds no current secret of G");
}

// spec/keys.md §4 (rotating needs only the role to rotate), §1 (Lists), §7 (History box): B and D, writers granted concurrently, each rotate read twice leaving the other out (each
// lacks the other's concurrent epochs, one n past A's), and A removes reader X, then is gone. Each knowing
// the removal is blocked (the newest concurrent epoch does not cover it) and rotates at once, lacking the
// other's concurrent epoch; the rotations make concurrent epochs, and each ends holding every concurrent epoch's secret (the rotations'
// history boxes, re-seals, and history adds for what they lacked). They stand: once A is
// back, nothing is due. X is boxed at none of the current epochs.
#[test]
fn concurrent_epochs_unboxed_with_departure_rotate_lacking_secrets() {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Write), (2, Role::Write), (3, Role::Read)]);
    let (b, d, x) = (tids[1], tids[2], tids[3]);
    let mut rotated = Vec::new();
    for (i, other) in [(1, d), (2, b)] {
        for _ in 0..2 {
            rotated.push(rotate_as(&mut lp, i, g, &[Role::Read].into(), &[(other, None)]).unwrap()[0]);
        }
    }
    lp.peers[0].engine.lower(&g, &Lowering { holder: x, new: None, retain: None }).unwrap();
    // A is gone: only B and D exchange
    lp.sync(0, 1).unwrap();
    lp.sync(0, 2).unwrap();
    lp.sync(1, 2).unwrap();
    lp.sync(2, 1).unwrap();
    for p in [1, 2] {
        assert!(!blocked_at(&mut lp, p, g).is_empty(), "peer {p} not blocked by the removal");
    }
    for p in [1, 2] {
        let (done, still) = lp.peers[p].engine.ensure_rotated(&g).unwrap();
        assert!(!done.commits.is_empty(), "peer {p} did not rotate lacking a concurrent epoch");
        assert!(still.is_empty(), "peer {p} still blocked: {still:?}");
    }
    for _ in 0..4 {
        for p in [1, 2] {
            let _ = lp.peers[p].engine.ensure_rotated(&g);
            let _ = lp.peers[p].engine.upkeep_after_pass(&g);
        }
        lp.sync(1, 2).unwrap();
        lp.sync(2, 1).unwrap();
    }
    for p in [1, 2] {
        assert!(blocked_at(&mut lp, p, g).is_empty(), "peer {p} still blocked under G");
        let e = lp.peers[p].engine.epochs(&g).unwrap();
        assert!(e.read.current().iter().all(|c| e.read.secret(c).is_some()), "peer {p} holds every current epoch");
        assert!(rotated.iter().all(|f| e.read.secret(f).is_some()), "peer {p} lacks a concurrent epoch's secret");
    }
    // A is back: the concurrent epochs stand, nothing due
    lp.sync_all().unwrap();
    assert_eq!(rounds_to_settle(&mut lp, g), vec![0], "nothing due");
    let s = lp.peers[1].engine.get_typed(&g, &ct::SECRETS).unwrap().unwrap();
    for e in lp.peers[1].engine.epochs(&g).unwrap().read.current() {
        assert!(!s.boxes.contains_key(&osis_keys::aspects::box_key(x, Role::Read, &e)), "X boxed at a current epoch");
    }
}

// spec/keys.md §4 (Validity of key writes: a `secrets.0` delta needs at least write unless it puts history boxes only), spec/keys.md §13 (History add: any holder may add): reader R's put of a history
// entry at G's current read epoch is valid at G's admin; its put of a box is not (at least
// write).
#[test]
fn reader_history_add_valid_box_put_not() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    let r = tids[1];
    let (e, secret) = {
        let ep = lp.peers[1].engine.epochs(&g).unwrap();
        let (e, s) = ep.read.newest_held().expect("R holds G's read");
        (e, s.clone())
    };
    let names = lp.peers[1].engine.run(|tx| Ok(tx.core.epochs(&g).unwrap().read.history_names(Role::Read, &e, &tx.core.names_held(&g)).unwrap())).unwrap();
    let ct = osis_crypto::seal_history(&secret, &g, Role::Read, &e, &osis_crypto::HistoryEntry { earlier: Vec::new(), names: names.to_value(), floor: 0, roles: Vec::new() }).unwrap();
    let mut m = Mutation::new();
    let history = [(osis_keys::aspects::history_key(Role::Read, &e), ct)].into_iter().collect();
    crate::flows::put_secrets(&mut m, g, &osis_keys::SecretsWrite { history, ..Default::default() }, true).unwrap();
    let add = lp.peers[1].engine.commit_hostile(m).unwrap().unwrap();
    let rcpt = lp.peers[1].engine.run(|tx| crate::flows::recipient(tx, r, Role::Read)).unwrap();
    let w = lp.peers[1]
        .engine
        .run(|tx| {
            let held = tx.core.epochs(&g).unwrap();
            Ok(osis_keys::box_holder(&g, &held, &osis_keys::HistoryBoxes::new(), &rcpt, &[Role::Read].into(), &mut *tx.rng)?.unwrap())
        })
        .unwrap();
    let mut m = Mutation::new();
    crate::flows::put_secrets(&mut m, g, &w, true).unwrap();
    let boxed = lp.peers[1].engine.commit_hostile(m).unwrap().unwrap();
    lp.sync(1, 0).unwrap();
    assert_eq!(lp.peers[0].engine.body_valid(&add, &g, &osis_base::Ak::new("secrets.0").unwrap()), Some(true), "a reader's history add");
    assert_eq!(lp.peers[0].engine.body_valid(&boxed, &g, &osis_base::Ak::new("secrets.0").unwrap()), Some(false), "a reader's box");
}

/// The box keys of `x`'s boxes in `t`'s `secrets.0` at peer `i`.
fn boxes_of(lp: &mut LocalPeer, i: usize, t: Tid, x: Tid) -> BTreeSet<ct::BoxKey> {
    let s = lp.peers[i].engine.get_typed(&t, &ct::SECRETS).unwrap().unwrap();
    s.boxes.keys().filter(|k| k.holder == osis_base::Weak(x)).cloned().collect()
}

// spec/keys.md §12 (a grant or re-seal boxes the holder at the current epochs held; after the rotations the node may make), spec/keys.md §11 Blocked: as
// `concurrent_epochs_unboxed_with_departure_rotate_lacking_secrets_*`, B and D admins, both blocked by A's
// removal of X (their concurrent epochs, each rotated twice, one n past A's). B grants fresh Z read: B
// rotates first (lacking D's concurrent epoch, superseding it), Z gets B's new epoch, and the removed X gets
// no box.
#[test]
fn grant_rotates_first_boxes_grantee_only() {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Admin), (2, Role::Admin), (3, Role::Read)]);
    let (x, z) = (tids[3], tids[4]);
    for (i, other) in [(1, 2), (2, 1)] {
        for _ in 0..2 {
            rotate_leaving_out(&mut lp, i, g, &BTreeSet::from([Role::Read]), &[other]);
        }
    }
    lp.peers[0].engine.lower(&g, &Lowering { holder: x, new: None, retain: None }).unwrap();
    lp.sync(0, 1).unwrap();
    lp.sync(0, 2).unwrap();
    lp.sync(1, 2).unwrap();
    lp.sync(2, 1).unwrap();
    for p in [1, 2] {
        assert!(!blocked_at(&mut lp, p, g).is_empty(), "peer {p} not blocked by the removal");
    }
    let before = boxes_of(&mut lp, 1, g, x);
    let done = lp.peers[1].engine.grant(&g, &z, &grant(Role::Read)).unwrap();
    assert_eq!(done.commits.len(), 2, "B rotated, then granted: {:?}", done.commits);
    assert!(blocked_at(&mut lp, 1, g).is_empty(), "B still blocked after its rotation");
    assert!(boxes_of(&mut lp, 1, g, x).is_subset(&before), "X boxed by the grant");
    let e = lp.peers[1].engine.epochs(&g).unwrap();
    assert_eq!(e.read.current().len(), 1, "B's rotation alone is current at B");
    let (m, _) = e.read.newest_held().unwrap();
    assert!(boxes_of(&mut lp, 1, g, z).contains(&osis_keys::aspects::box_key(z, Role::Read, &m)), "Z not boxed at the rotation");
    lp.sync(1, 4).unwrap();
    assert!(lp.peers[4].engine.epochs(&g).unwrap().read.secret(&m).is_some(), "Z holds no secret of the rotation");
}

// spec/permissions.md §2.3 (finalize), spec/keys.md §14 (re-seal a current holder): admin X (2) lacks write
// (rotated leaving it out), so it may finalize writer D's (1) ended grant but cannot; A then
// rotated read leaving D out. X boxes D nothing (a re-seal of an ended grant it
// must finalize is no box to a current holder), so D never reads the new read epoch.
#[test]
fn ended_holder_not_resealed() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Write), (2, Role::Admin)]);
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Write]), &[2]);
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    let timed = ct::Grant { until: Some(until), ..grant(Role::Write) };
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(timed), retain: None }).unwrap();
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read]), &[1]);
    lp.sync(0, 2).unwrap();
    lp.peers[2].clock.advance(1_000);
    let me = tids[2];
    assert!(!lp.peers[2].engine.run(|tx| Ok(crate::flows::grants::finalizable(tx.core, &me, &g))).unwrap().is_empty(), "X may finalize D");
    let (e, _) = lp.peers[2].engine.epochs(&g).unwrap().read.newest_held().unwrap();
    let _ = lp.peers[2].engine.upkeep_after_pass(&g);
    let d = tids[1];
    let _ = lp.peers[2].engine.run(|tx| super::reseal_one(tx, g, d, &BTreeSet::from([Role::Read]), super::Reseal::Missing));
    assert!(!boxes_of(&mut lp, 2, g, tids[1]).contains(&osis_keys::aspects::box_key(tids[1], Role::Read, &e)), "X boxed ended D at the new read epoch");
}

// spec/permissions.md §2.3 (finalize): lacking a secret, wait for a re-seal, spec/keys.md §14 (re-seal):
// writers B and D, granted concurrently, each rotate G's read leaving the other out; reader X's
// grant ends by `until` and mint admin A is gone. Each may finalize X but lacks the other's
// concurrent epoch (made by a writer); each re-seals the other at its own concurrent epoch (X, ended, boxed nothing),
// then finalizes, and a rotation supersedes both.
#[test]
fn concurrent_epochs_with_ended_grant_finalize_after_reseal() {
    let mut lp = synced(4);
    let (b, d, x) = (lp.peers[1].engine.tid(), lp.peers[2].engine.tid(), lp.peers[3].engine.tid());
    let g = sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&g, &b, &grant(Role::Write)).unwrap();
    lp.peers[0].engine.grant(&g, &d, &grant(Role::Write)).unwrap();
    let until = Time(lp.peers[0].engine.core.now().0 + 100);
    lp.peers[0].engine.grant(&g, &x, &ct::Grant { until: Some(until), ..grant(Role::Read) }).unwrap();
    lp.sync_all().unwrap();
    rotate_leaving_out(&mut lp, 1, g, &BTreeSet::from([Role::Read]), &[2]);
    rotate_leaving_out(&mut lp, 2, g, &BTreeSet::from([Role::Read]), &[1]);
    lp.sync(1, 2).unwrap();
    lp.sync(2, 1).unwrap();
    for p in [1, 2] {
        lp.peers[p].clock.advance(1_000);
        assert!(!lp.peers[p].engine.epochs(&g).unwrap().read.holds_current(), "peer {p} holds both concurrent epochs");
    }
    for _ in 0..4 {
        for p in [1, 2] {
            let _ = lp.peers[p].engine.upkeep_after_pass(&g);
            let _ = lp.peers[p].engine.ensure_rotated(&g);
        }
        lp.sync(1, 2).unwrap();
        lp.sync(2, 1).unwrap();
    }
    for p in [1, 2] {
        assert!(lp.peers[p].engine.core.key_holders(&g).iter().all(|h| h.0 != x), "peer {p}: X not finalized");
        assert!(blocked_at(&mut lp, p, g).is_empty(), "peer {p} still blocked under G");
        let e = lp.peers[p].engine.epochs(&g).unwrap();
        assert!(e.read.holds_current(), "peer {p} lacks a current read epoch");
        let (n, _) = e.read.newest_held().unwrap();
        assert!(!boxes_of(&mut lp, p, g, x).contains(&osis_keys::aspects::box_key(x, Role::Read, &n)), "X boxed at the newest read epoch");
    }
}

// spec/keys.md §7 (History box), §11 (Encrypting under: a history entry is encrypted under its
// epoch): A removes reader P (f) and rotates again (g1); B, unaware, rotates twice (e1, e2),
// boxing P. At A, e2 is current beside g1 and does not cover P's removal: the history box A
// would write at e2 (a grant or re-seal made while blocked) copies what e2's entries list and
// adds nothing, so P, holding e2, never gets f; at g1 it carries f.
#[test]
fn blocked_epoch_history_carries_nothing_new() {
    let read = BTreeSet::from([Role::Read]);
    let (mut lp, g, tids) = granted(3, &[(1, Role::Admin), (2, Role::Read)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let f = newest_read(&lp, 0, g).unwrap();
    rotate_leaving_out(&mut lp, 0, g, &read, &[]);
    let g1 = newest_read(&lp, 0, g).unwrap();
    rotate_leaving_out(&mut lp, 1, g, &read, &[]);
    rotate_leaving_out(&mut lp, 1, g, &read, &[]);
    let e2 = newest_read(&lp, 1, g).unwrap();
    send_skipping(&mut lp, 1, 0, &BTreeSet::new());
    let me = tids[0];
    let (cur, hist, blocked) = lp.peers[0]
        .engine
        .run(|tx| {
            let deps = super::departures(tx, &g)?;
            let blocked = super::blocked_epoch(tx, &me, &g, Role::Read, &e2, &deps, super::Walk::Encrypt)?;
            Ok((tx.core.epochs(&g).unwrap().read.current(), super::history_boxes(tx, &me, &g)?, blocked))
        })
        .unwrap();
    assert_eq!(BTreeSet::from_iter(cur), BTreeSet::from([g1, e2]), "g1 and e2 current at A");
    assert!(f.n() < e2.n() && blocked, "e2 does not cover P's removal");
    assert!(!hist[&(Role::Read, e2)].earlier.contains_key(&f), "A's history at e2 hands P f");
    assert!(hist[&(Role::Read, g1)].earlier.contains_key(&f), "A's history at g1 lacks f");
}

// notes/engine.md, Derived values. A thing's epochs are derived when
// something they are read from changed, not per ask and not per commit held.
#[test]
fn epochs_are_derived_once_per_change_of_what_they_read() {
    let mut lp = synced(2);
    let (t, other) = (sealable_actor(&mut lp, 0), sealable_actor(&mut lp, 0));
    let w = lp.peers[1].engine.tid();
    let derived = |lp: &mut LocalPeer| {
        osis_base::costs::take();
        assert!(lp.peers[0].engine.core.epochs(&t).is_some());
        osis_base::costs::take().iter().filter(|x| x.0 == "epochs").map(|x| x.2).sum::<u64>()
    };
    derived(&mut lp);
    assert_eq!(derived(&mut lp), 0, "asked again");
    let ak = osis_base::Ak::new("x:a.0").unwrap();
    for i in 0..5 {
        for on in [t, other] {
            let mut m = Mutation::new();
            m.set(on, &ak, &osis_base::Value::Int(i)).unwrap();
            lp.peers[0].commit(m).unwrap();
        }
    }
    assert_eq!(derived(&mut lp), 0, "content commits, on it and elsewhere");
    lp.peers[0].engine.grant(&t, &w, &grant(Role::Write)).unwrap();
    // derived again during the grant (its units judged, `per_unit::heads::owns`) or at the ask
    let during: u64 = osis_base::costs::take().iter().filter(|x| x.0 == "epochs").map(|x| x.2).sum();
    assert!(during + derived(&mut lp) > 0, "a grant on it");
}

/// Peers: 0 = mint admin A of `g`, 1 = admin a2, 2 = reader M, 3 = admin R. A removes M (L),
/// then lowers a2 to write (D); a2 has not seen D, so what it writes on `g`'s grants after
/// it applies nowhere that holds D.
fn lowered_unaware() -> (LocalPeer, Tid, Vec<Tid>, BTreeSet<osis_base::CommitId>) {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[0].clock.advance(1_000);
    let before = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    let dem: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    lp.peers[1].clock.advance(5_000);
    (lp, g, tids, dem)
}

// spec/keys.md §9 (Unsuperseded), §1 (Lists), §13 (withdraws): peers A (0, mint admin), a2 (1, admin), M
// (2, reader), R (3, admin). A lowers a2 to write (D); a2, unaware, removes M (W); R, holding W
// but not D, rotates read (e_R, naming W, boxing no M). At A, W applies nothing (a2 a writer at
// its point): M reads on, and e_R's names are met at no holder of its secret, yet e_R is current
// at M (it lacks the secret: established by its commit alone). R, its rotator, withdraws it: a
// rotation listing it, which every holder counts alike.
#[test]
fn unmet_epoch_withdrawn_by_its_rotator() {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    lp.peers[1].clock.advance(5_000);
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync(1, 3).unwrap();
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    let e_r = newest_read(&lp, 3, g).unwrap();
    lp.sync_all().unwrap();
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_some(), "M reads on at A");
    let read = |lp: &LocalPeer, p: usize| lp.peers[p].engine.epochs(&g).unwrap().read.clone();
    assert!(!read(&lp, 3).is_established(&e_r) && read(&lp, 3).unsuperseded().contains(&e_r), "e_R unmet at R, unsuperseded");
    assert!(read(&lp, 2).is_current(&e_r), "e_R current at M");
    rounds_to_settle(&mut lp, g);
    for p in 1..4 {
        assert_eq!(read(&lp, p).current(), read(&lp, 0).current(), "peers 0 and {p} count different current read epochs");
    }
    let newest = read(&lp, 0).newest().unwrap();
    assert!(read(&lp, 2).secret(&newest).is_some(), "M holds the newest read epoch");
}

/// Puts `k` = `v` on `g`'s content aspect `x:m.0` by peer `i`.
pub(super) fn put_on(lp: &mut LocalPeer, i: usize, g: Tid, k: &str, v: i64) {
    lp.advance(7);
    let mut m = Mutation::new();
    let path = vec![osis_crdt::PathSeg::Key(osis_base::Value::Str(k.into()))];
    m.op(g, &osis_base::Ak::new("x:m.0").unwrap(), osis_crdt::PathOp { path, op: osis_crdt::Op::Put(osis_base::Value::Int(v)) }).unwrap();
    lp.peers[i].commit(m).unwrap();
}

/// Whether peer `i` reads key `k` on `g`'s `x:m.0`.
pub(super) fn reads_key(lp: &mut LocalPeer, i: usize, g: Tid, k: &str) -> bool {
    let v = lp.peers[i].engine.get(&g, &osis_base::Ak::new("x:m.0").unwrap()).unwrap();
    matches!(v, Some(osis_base::Value::Map(m)) if m.contains_key(&osis_base::Value::Str(k.into())))
}

/// `unmet_epoch_withdrawn_by_its_rotator`'s shape with N (4) not yet a holder, settled (e_R
/// withdrawn), then A writes "after". R's write of "w" under e_R before D reaches it, as its unit
/// entry (sealed at writing): made on a copy of the world, so no peer holds it but by this blob.
/// Returns e_R and that entry. Built once per test process, a copy each call.
fn withdrawn_shape() -> (LocalPeer, Tid, Vec<Tid>, osis_crypto::Epoch, Vec<crate::local_peer::SealedPackage>) {
    let (lp, (g, tids, e_r, entry)) = LocalPeer::cached("rotation::tests::withdrawn_shape", || {
        let (lp, g, tids, e_r, entry) = build_withdrawn_shape();
        (lp, (g, tids, e_r, entry))
    });
    (lp, g, tids, e_r, entry)
}

fn build_withdrawn_shape() -> (LocalPeer, Tid, Vec<Tid>, osis_crypto::Epoch, Vec<crate::local_peer::SealedPackage>) {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    lp.peers[1].clock.advance(5_000);
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync(1, 3).unwrap();
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    let e_r = newest_read(&lp, 3, g).unwrap();
    let mut at_write = lp.copy().unwrap();
    let before = commit_ids(&mut at_write, 3);
    put_on(&mut at_write, 3, g, "w", 1);
    let w: Vec<_> = commit_ids(&mut at_write, 3).difference(&before).copied().collect();
    let entry = at_write.sealed(3, &w).unwrap();
    assert_eq!(entry.len(), 1, "R's write sealed alone, nothing due first");
    lp.sync_all().unwrap();
    rounds_to_settle(&mut lp, g);
    put_on(&mut lp, 0, g, "after", 2);
    lp.sync_all().unwrap();
    (lp, g, tids, e_r, entry)
}

// spec/validity.md §1.4, a removal voided by its author's concurrent lowering,
// spec/keys.md §9 (Uses: established only): what R wrote under e_R while it held a2's removal
// of M applying (W) reaches only e_R's box holders. M, a reader all along once D arrives, and N,
// granted after, read what came after and never "w": e_R's names are met at no holder of its
// secret, so it goes in no history box (a node lacking a re-grant of a2 ordered between D and W
// would otherwise hand M content written while M was removed).
#[test]
fn withdrawn_epoch_content_reaches_its_box_holders_only() {
    let (mut lp, g, tids, e_r, entry) = withdrawn_shape();
    lp.peers[0].engine.grant(&g, &tids[4], &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    rounds_to_settle(&mut lp, g);
    for p in 0..5 {
        lp.deliver_sealed(p, &entry).unwrap();
    }
    for p in [0, 1, 3] {
        assert!(reads_key(&mut lp, p, g, "w"), "e_R's box holder {p} reads what R wrote under it");
    }
    for p in [2, 4] {
        assert!(lp.peers[p].engine.epochs(&g).unwrap().read.reading_secret(&e_r).is_none(), "peer {p} holds e_R's secret");
        assert!(reads_key(&mut lp, p, g, "after"), "peer {p} reads what came after");
        assert!(!reads_key(&mut lp, p, g, "w"), "peer {p}, boxed nowhere at e_R, reads what R wrote under it");
    }
}

// spec/keys.md §9 (A `secrets.0` snapshot leaves out every live box: at epochs not
// established, names aside), spec/history.md §5: a withdrawn epoch (names unmet at every holder of
// its secret) keeps its boxes in `secrets.0` for good, and they are carried (names aside), so its
// holders cover and drop them. Invariant: a holder compacts, drops the covered bodies and still reads what
// was written under e_R; a node granted after and fed by it judges every `secrets.0` part and the
// current epochs as the compactor does. Two cases set every choice both ways: the compactor (A or
// another admin), its `keys.0` compacted too or not, restarts around the drop or none, N fed in
// order or reversed.
#[test]
fn withdrawn_epoch_compacts_judged_alike() {
    let mut dropped = 0;
    for (case, (c, compact_keys, restarts, reversed)) in [(0, true, false, false), (3, false, true, true)].into_iter().enumerate() {
        let case = case as u64;
        let (mut lp, g, tids, e_r, entry) = withdrawn_shape();
        let (keys, secrets) = (osis_base::Ak::new("keys.0").unwrap(), osis_base::Ak::new("secrets.0").unwrap());
        lp.advance(1 + 500 * case);
        if compact_keys {
            lp.peers[c].engine.snapshot(&g, &keys).unwrap().unwrap();
        }
        lp.peers[c].engine.snapshot(&g, &secrets).expect("a withdrawn epoch blocks compaction").unwrap();
        lp.advance(osis_base::format::ROLE_KEEP_MS + 1 + case * 2 * 86_400_000);
        if restarts {
            lp.peers[c].restart(case).unwrap();
        }
        dropped += drop_covered(&mut lp, c, g);
        if restarts {
            lp.peers[c].restart(case + 100).unwrap();
        }
        assert!(lp.peers[c].engine.epochs(&g).unwrap().read.reading_secret(&e_r).is_some(), "case {case}: compactor {c} lost e_R's secret");
        // R's entry under e_R, arriving now, still opens there
        lp.deliver_sealed(c, &entry).unwrap();
        assert!(reads_key(&mut lp, c, g, "w"), "case {case}: compactor {c} reads nothing R wrote under e_R");
        // N, granted now, gets what c holds, in some order
        lp.peers[0].engine.grant(&g, &tids[4], &grant(Role::Read)).unwrap();
        lp.sync(0, c).unwrap();
        let mut pks = lp.packages_to(c, 4).unwrap();
        if reversed {
            pks.reverse();
        }
        for _ in 0..2 {
            for pk in &pks {
                let _ = lp.peers[4].receive(&pk.bytes, pk.blobs.clone());
            }
        }
        // N takes its grant by the fire, after the commits or before them
        lp.tell_unless_held(4).unwrap();
        let read = |lp: &LocalPeer, p: usize| lp.peers[p].engine.epochs(&g).unwrap().read.clone();
        assert_eq!(read(&lp, 4).current(), read(&lp, c).current(), "case {case}: N and compactor {c} count different current read epochs");
        assert!(reads_key(&mut lp, 4, g, "after"), "case {case}: N reads nothing of what came after");
        // the snapshot vouches for no names: N, granted after, still never gets e_R (R9); what it
        // reads of "w" proves nothing here, as packages carry c's opened commits in the clear
        assert!(read(&lp, 4).reading_secret(&e_r).is_none(), "case {case}: N, granted after, holds e_R's secret");
        let differ: Vec<_> = secrets_verdicts(&lp, c, 4, g).into_iter().filter(|(_, a, b)| a != b).collect();
        assert!(differ.is_empty(), "case {case}: compactor {c} and N judge `secrets.0` parts differently: {differ:?}");
    }
    assert!(dropped > 0, "no compactor dropped a covered body");
}

/// Node-sync's covered drop (`CoverPass`, role snapshots included) over `t`'s `keys.0` and `secrets.0` at peer `i`: each held body (not a snapshot) that
/// a held valid snapshot covers drops once past its keep bound (`Engine::drop_from`). Returns how
/// many dropped.
pub(super) fn drop_covered(lp: &mut LocalPeer, i: usize, t: Tid) -> usize {
    let e = &mut lp.peers[i].engine;
    let now = e.wall().0;
    let mut n = 0;
    for ak in ["keys.0", "secrets.0"].map(|k| osis_base::Ak::new(k).unwrap()) {
        let k = (t, ak.clone());
        let snaps: Vec<osis_base::CommitId> = e.core.held_snapshots(&k).map(|x| x.1).filter(|s| crate::retention::bounds::valid_snapshot_held(&e.core, s, &t, &ak)).collect();
        let bodies: Vec<osis_base::CommitId> = e.core.durable_on(&k).filter(|c| e.header(c).is_some_and(|h| !h.kind.is_compaction())).collect();
        for c in bodies {
            for s in &snaps {
                if !e.droppable_if_covered(&c, &t, &ak) || e.covered(s, &c, &t, &ak).unwrap() != Some(true) {
                    continue;
                }
                let due = e.drop_from(&c, &t, &ak).unwrap();
                if due <= now {
                    e.drop_body(&c, &t, &ak).unwrap();
                    n += 1;
                }
                break;
            }
        }
    }
    n
}

/// Each commit with a `secrets.0` part on `t` held at both peers `i` and `j`, with that part's
/// verdict at each.
pub(super) fn secrets_verdicts(lp: &LocalPeer, i: usize, j: usize, t: Tid) -> Vec<(osis_base::CommitId, bool, bool)> {
    let held = |k: usize, c: &osis_base::CommitId| {
        let m = lp.peers[k].engine.core.ix.commits.get(c)?;
        let ai = m.view.aspects.iter().position(|x| x.tid == t && x.ak.as_str() == "secrets.0")?;
        m.holds(ai).then(|| m.valid_at(ai))
    };
    let ids: Vec<osis_base::CommitId> = lp.peers[i].engine.commit_ids();
    ids.into_iter().filter_map(|c| Some((c, held(i, &c)?, held(j, &c)?))).collect()
}

/// Whether A (peer 0) may encrypt under an epoch of `g` that M (2) opens from `from`'s state.
fn removed_reader_reads(lp: &mut LocalPeer, g: Tid, tids: &[Tid], from: usize) -> bool {
    removed_opens(lp, g, tids, from, Role::Read)
}

/// Whether A (peer 0) may encrypt under an epoch of role `r` of `g` that M (2) opens from
/// `from`'s state.
fn removed_opens(lp: &mut LocalPeer, g: Tid, tids: &[Tid], from: usize, r: Role) -> bool {
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "M removed at A");
    let newest = lp.peers[0].engine.epochs(&g).and_then(|e| e.role(r).newest_held().map(|x| x.0));
    !blocked_at(lp, 0, g).contains(&r) && newest.is_some_and(|n| openable(lp, from, &[g], tids[2], BTreeSet::new()).contains(&(g, r, n)))
}

// spec/keys.md §10 (Covers: a void tail write named void): a2, holding L but not D, re-grants
// M, boxing it at A's epoch e_L. At A the re-grant is ordered after D and applies nothing
// (invalid, not audited): a tail write e_L does not name void, so A rotates rather than
// encrypting under e_L, which M opens.
#[test]
fn regrant_invalid_here_boxes_removed_reader() {
    let (mut lp, g, tids, dem) = lowered_unaware();
    send_skipping(&mut lp, 0, 1, &dem);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    lp.sync(1, 0).unwrap();
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "A encrypts under an epoch M opens");
}

// spec/keys.md §10 (Covers): a2, holding neither L nor D, removes M (W) and re-grants it (G);
// R, holding both, rotates naming W and boxing M. At A, W and G apply nothing: W takes nothing
// (a2 a writer at its point) and G is a tail write R's epoch does not name void, so A rotates.
#[test]
fn later_removal_named_by_reraising_rotator() {
    let (mut lp, g, tids, _) = lowered_unaware();
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[1].clock.advance(1_000);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    lp.sync(1, 3).unwrap();
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    lp.sync(3, 0).unwrap();
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "A encrypts under R's epoch, which M opens");
}

// spec/keys.md §10 (Covers: a void tail write named void): a2, holding L but not D, re-grants
// M (G); R, holding L and G but not D, rotates naming L and boxing M. At A, G applies nothing:
// R's epoch names L only, not G void, so A rotates rather than encrypting under it.
#[test]
fn regrant_invalid_here_named_by_no_rotator_that_applied_it() {
    let (mut lp, g, tids, dem) = lowered_unaware();
    send_skipping(&mut lp, 0, 1, &dem);
    send_skipping(&mut lp, 0, 3, &dem);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    lp.sync(1, 3).unwrap();
    assert!(lp.peers[3].engine.core.role_now(&tids[2], &g).is_some(), "R sees M re-granted");
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    let r = newest_read(&lp, 3, g).unwrap();
    lp.sync(3, 0).unwrap();
    assert!(openable(&mut lp, 3, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, r)), "R's epoch boxes M");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 3), "A encrypts under R's epoch, which M opens");
}

// spec/keys.md §6 (Names: void, apart from applied): peers A (0), a2 (1), M (2, reader), R
// (3), a3 (4). A removes M (L) and lowers a2 and a3 to write (D, T); a3, holding L but neither,
// raises M to write (W); a2, holding L but neither, not W, grants M read (G, ordered after W).
// R holds L, W and G, not D or T: G lowers M from write there, so R's rotation names G applied
// and boxes M as a reader. At A, W and G apply nothing: tail writes R's epoch names not void
// (G applied is another name), and A rotates.
#[test]
fn raise_applied_as_lowering_elsewhere_covers_nothing() {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin), (4, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[0].clock.advance(1_000);
    let before = commit_ids(&mut lp, 0);
    for h in [1, 4] {
        lp.peers[0].engine.lower(&g, &Lowering { holder: tids[h], new: Some(grant(Role::Write)), retain: None }).unwrap();
    }
    let dem: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    for to in [1, 3, 4] {
        send_skipping(&mut lp, 0, to, &dem);
    }
    lp.peers[4].clock.advance(3_000);
    lp.peers[4].engine.grant(&g, &tids[2], &grant(Role::Write)).unwrap();
    lp.sync(4, 3).unwrap();
    lp.peers[1].clock.advance(5_000);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    lp.sync(1, 3).unwrap();
    assert_eq!(lp.peers[3].engine.core.role_now(&tids[2], &g), Some(Role::Read), "G lowers M to read at R");
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    let r = newest_read(&lp, 3, g).unwrap();
    lp.sync(4, 0).unwrap();
    lp.sync(3, 0).unwrap();
    assert!(openable(&mut lp, 3, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, r)), "R's epoch boxes M");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 3), "A encrypts under R's epoch, which M opens");
}

// spec/keys.md §6 (Grant writes: a write counts by its author's write at its point): a2,
// holding L but not D, re-grants M (G); R, holding G but not D, removes a2 (D2) and rotates,
// boxing M. At A, G applies nothing and a2 holds nothing now: G still counts (a2 was a writer at
// its point), and R's epoch does not name it void, so A rotates rather than encrypting under it.
#[test]
fn raise_by_author_removed_since_lowers() {
    let (mut lp, g, tids, dem) = lowered_unaware();
    send_skipping(&mut lp, 0, 1, &dem);
    send_skipping(&mut lp, 0, 3, &dem);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    lp.sync(1, 3).unwrap();
    lp.peers[3].clock.advance(10_000);
    lp.peers[3].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let r = newest_read(&lp, 3, g).unwrap();
    assert!(openable(&mut lp, 3, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, r)), "R's removal epoch boxes M");
    lp.sync(1, 0).unwrap();
    lp.sync(3, 0).unwrap();
    assert!(lp.peers[0].engine.core.role_now(&tids[1], &g).is_none(), "a2 removed at A");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 3), "A encrypts under R's epoch, which M opens");
}

// spec/keys.md §6 (Met; void): a void name only where its write applies nothing; a raise void here through a holder's lowering: P
// is admin of g through holder k (k admin on g). A removes M (L); Q removes P from k (D: a
// writer of k would still add M by k's admin on g, spec/permissions.md §2.3 Path's may-grant).
// P, holding L but not D, re-grants M on g (R); at A, R applies nothing (P writes g through k)
// and A rotates g, naming R as a raise of M. A's names hold nothing on k: P, still lacking D,
// re-seals M at A's epoch, and A must not then encrypt under an epoch M opens.
#[test]
fn raise_invalid_through_holder_resealed() {
    let mut lp = synced(4);
    let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
    let g = sealable_actor(&mut lp, 0);
    let k = sealable_actor(&mut lp, 3);
    lp.grant_through(3, k, tids[1], &grant(Role::Admin));
    lp.sync_all().unwrap();
    lp.grant_through(0, g, k, &grant(Role::Admin));
    lp.grant_through(0, g, tids[2], &grant(Role::Read));
    lp.sync_all().unwrap();
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    let before = commit_ids(&mut lp, 3);
    lp.peers[3].engine.lower(&k, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    let dem: BTreeSet<_> = commit_ids(&mut lp, 3).difference(&before).copied().collect();
    lp.sync(3, 0).unwrap();
    lp.peers[1].clock.advance(5_000);
    lp.grant_through(1, g, tids[2], &grant(Role::Read));
    assert!(lp.peers[1].engine.core.role_now(&tids[2], &g).is_some(), "R applies at P");
    lp.sync(1, 0).unwrap();
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "R applies nothing at A");
    lp.peers[0].clock.advance(10_000);
    assert!(!lp.peers[0].engine.ensure_rotated(&g).unwrap().0.commits.is_empty(), "A rotates for R");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "A's own rotation boxes M");
    send_skipping(&mut lp, 0, 1, &dem);
    send_skipping(&mut lp, 3, 1, &dem);
    assert!(lp.peers[1].engine.core.role_now(&tids[2], &g).is_some(), "P still lacks D");
    let _ = lp.peers[1].engine.upkeep_after_pass(&g).unwrap();
    lp.sync(1, 0).unwrap();
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "A encrypts under an epoch M opens");
    lp.sync_all().unwrap();
    let rounds = rounds_to_settle(&mut lp, g);
    assert_eq!(rounds.last(), Some(&0), "settles: {rounds:?}");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "settled: A encrypts under an epoch M opens");
}

// spec/keys.md §10 (Covers: every void tail write named void, an older one included): A (0)
// removes M (2) (L) and lowers a2 (1) to write (D); O2 (5) lowers a3 (4) to write (T), unseen
// by A. a3, holding L but not T, re-grants M (G3); a2, holding L but not D, re-grants M after it
// (G2). A, holding G2 but not G3 or T, rotates naming L and G2 void. R (3) holds L, D, G2 and
// G3, not T: G2 applies nothing there, so A's names are met, but G3 holds M a reader there, and
// R re-seals M at A's epoch. At A, once T and G3 arrive, G3 is a void tail write too: A must not
// encrypt under an epoch M opens. Alike with M re-granted sync.
#[test]
fn raise_name_over_older_raise_resealed_each_role() {
    for r in [Role::Read, Role::Sync] {
        raise_name_over_older_raise_resealed(r);
    }
}

fn raise_name_over_older_raise_resealed(r: Role) {
    let (mut lp, g, tids) = granted(6, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin), (4, Role::Admin), (5, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[0].clock.advance(1_000);
    let before = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    let d: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    lp.peers[5].clock.advance(1_000);
    lp.peers[5].engine.lower(&g, &Lowering { holder: tids[4], new: Some(grant(Role::Write)), retain: None }).unwrap();
    for to in [1, 4] {
        send_skipping(&mut lp, 0, to, &d);
    }
    send_skipping(&mut lp, 0, 3, &BTreeSet::new());
    lp.peers[4].clock.advance(3_000);
    lp.peers[4].engine.grant(&g, &tids[2], &grant(r)).unwrap();
    send_skipping(&mut lp, 4, 3, &BTreeSet::new());
    lp.peers[1].clock.advance(5_000);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(r)).unwrap();
    send_skipping(&mut lp, 1, 0, &BTreeSet::new());
    send_skipping(&mut lp, 1, 3, &BTreeSet::new());
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "G2 applies nothing at A");
    lp.peers[0].clock.advance(10_000);
    assert!(!lp.peers[0].engine.ensure_rotated(&g).unwrap().0.commits.is_empty(), "A rotates for G2");
    assert!(!removed_opens(&mut lp, g, &tids, 0, r), "{r:?}: A's own rotation boxes M");
    send_skipping(&mut lp, 0, 3, &BTreeSet::new());
    assert_eq!(lp.peers[3].engine.core.role_now(&tids[2], &g), Some(r), "G3 holds M at R");
    assert!(!lp.peers[3].engine.upkeep_after_pass(&g).unwrap().commits.is_empty(), "R re-seals M at A's epoch");
    send_skipping(&mut lp, 3, 0, &BTreeSet::new());
    send_skipping(&mut lp, 5, 0, &BTreeSet::new());
    assert!(!removed_opens(&mut lp, g, &tids, 0, r), "{r:?}: A encrypts under an epoch M opens");
    lp.sync_all().unwrap();
    let rounds = rounds_to_settle(&mut lp, g);
    assert_eq!(rounds.last(), Some(&0), "settles: {rounds:?}");
    assert!(!removed_opens(&mut lp, g, &tids, 0, r), "{r:?} settled: A encrypts under an epoch M opens");
}

// spec/keys.md §10 (Covers): a drop over an older raise: g's mint admin is O (a holder A made, W
// an admin of it). A (0) removes M (2) (L); O2 (5) lowers a3 (4) to write on g (T), unseen by
// A. a3, holding L but not T, re-grants M (G3); W (1) grants M (C); A lowers W on O (X)
// without C, so X's audit drops C. A, holding C but not G3 or T, rotates g naming L and C void. R
// (3) holds L, C, X and G3, not T: C applies nothing there, so G3 holds M a reader there and R
// re-seals M at A's epoch. At A, once T and G3 arrive, G3 is a void tail write: A must
// not encrypt under an epoch M opens.
#[test]
fn drop_over_older_raise_resealed() {
    let mut lp = synced(6);
    let tids: Vec<Tid> = (0..6).map(|i| lp.peers[i].engine.tid()).collect();
    let o = sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&o, &tids[1], &grant(Role::Admin)).unwrap();
    let mut m = Mutation::new();
    let g = lp.peers[0].engine.new_thing(&mut m, o);
    lp.peers[0].commit(m).unwrap();
    lp.hold(g);
    lp.peers[0].engine.set_actor(&g, true).unwrap();
    lp.peers[0].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    for h in [3, 4, 5] {
        lp.peers[0].engine.grant(&g, &tids[h], &grant(Role::Admin)).unwrap();
    }
    lp.sync_all().unwrap();
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[5].clock.advance(1_000);
    let before = commit_ids(&mut lp, 5);
    lp.peers[5].engine.lower(&g, &Lowering { holder: tids[4], new: Some(grant(Role::Write)), retain: None }).unwrap();
    let t: BTreeSet<_> = commit_ids(&mut lp, 5).difference(&before).copied().collect();
    lp.peers[4].clock.advance(3_000);
    lp.peers[4].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    send_skipping(&mut lp, 4, 3, &BTreeSet::new());
    lp.peers[1].clock.advance(4_000);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Read)).unwrap();
    lp.peers[0].clock.advance(6_000);
    lp.peers[0].engine.lower(&o, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    send_skipping(&mut lp, 1, 0, &BTreeSet::new());
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "C audited away at A");
    lp.peers[0].clock.advance(10_000);
    assert!(!lp.peers[0].engine.ensure_rotated(&g).unwrap().0.commits.is_empty(), "A rotates for the drop");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "A's own rotation boxes M");
    // every other node gets C past X's `ts` by its own clock (A's runs ahead)
    for p in 1..6 {
        lp.peers[p].clock.advance(20_000);
    }
    send_skipping(&mut lp, 0, 3, &t);
    assert_eq!(lp.peers[3].engine.core.role_now(&tids[2], &g), Some(Role::Read), "G3 holds M at R");
    assert!(!lp.peers[3].engine.upkeep_after_pass(&g).unwrap().commits.is_empty(), "R re-seals M at A's epoch");
    send_skipping(&mut lp, 3, 0, &BTreeSet::new());
    send_skipping(&mut lp, 5, 0, &BTreeSet::new());
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "A encrypts under an epoch M opens");
    lp.sync_all().unwrap();
    let rounds = rounds_to_settle(&mut lp, g);
    assert_eq!(rounds.last(), Some(&0), "settles: {rounds:?}");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 0), "settled: A encrypts under an epoch M opens");
}

// spec/keys.md §10 (Covers: the tail write taking M below r named, beside the void ones): A (0)
// lowers a2 (1) to write (D), then removes reader M (2) (L). a2, holding neither, raises M to
// write (W, ordered after L; it applies nothing where D is held). X (3, an admin) holds D and W
// but not L: X sees M a reader, boxes it and names W void. At A, X's epoch names the void raise
// after L but not L: a node where its names are met may lack L and hold M a reader, as X did.
// A must not encrypt under it.
#[test]
fn raise_named_without_the_removal_before_it() {
    let (mut lp, g, tids) = granted(4, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    lp.sync(0, 3).unwrap();
    lp.peers[0].clock.advance(1_000);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.peers[1].clock.advance(5_000);
    lp.peers[1].engine.grant(&g, &tids[2], &grant(Role::Write)).unwrap();
    lp.sync(1, 3).unwrap();
    assert_eq!(lp.peers[3].engine.core.role_now(&tids[2], &g), Some(Role::Read), "W applies nothing at X, M a reader");
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    let x = newest_read(&lp, 3, g).unwrap();
    assert!(openable(&mut lp, 3, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, x)), "X's epoch boxes M");
    lp.sync(1, 0).unwrap();
    lp.sync(3, 0).unwrap();
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "M removed at A");
    let me = tids[0];
    let (established, blocked) = lp.peers[0]
        .engine
        .run(|tx| {
            let deps = super::departures(tx, &g)?;
            let est = tx.core.epochs(&g).is_some_and(|e| e.read.is_established(&x) && e.read.secret(&x).is_some());
            Ok((est, super::blocked_epoch(tx, &me, &g, Role::Read, &x, &deps, super::Walk::Encrypt)?))
        })
        .unwrap();
    assert!(established, "X's epoch established at A");
    assert!(blocked, "A encrypts under X's epoch, which M opens");
}

// spec/keys.md §6 (Met: an applied name only where its write stands): A (0)
// lowers a2 (1) to write (D), then removes reader M (2) (L). a2, holding neither, removes M
// too (L2, after both): at A, L2 applies nothing (a2 is a writer at its point) and would apply
// over nothing. X (3, an admin) holds L2 but neither D nor L: L2 applies there, and X's
// rotation names it, leaving M out. V (4, an admin) holds D, L2 and X's rotation, not L: M is a
// reader there, and L2 does not stand there (a2 a writer at its point), so V does not
// establish X's epoch and re-seals M at nothing of it. At A, L2 does not stand either: A must
// not use X's epoch.
#[test]
fn removal_by_lowered_admin_pins_nothing() {
    let (mut lp, g, tids) = granted(5, &[(1, Role::Admin), (2, Role::Read), (3, Role::Admin), (4, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    lp.peers[0].clock.advance(1_000);
    let before = commit_ids(&mut lp, 0);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let l: BTreeSet<_> = commit_ids(&mut lp, 0).difference(&before).copied().collect();
    lp.peers[1].clock.advance(5_000);
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    send_skipping(&mut lp, 1, 3, &BTreeSet::new());
    lp.peers[3].clock.advance(10_000);
    rotate_leaving_out(&mut lp, 3, g, &BTreeSet::from([Role::Read]), &[]);
    let x = newest_read(&lp, 3, g).unwrap();
    send_skipping(&mut lp, 0, 4, &l);
    send_skipping(&mut lp, 1, 4, &BTreeSet::new());
    send_skipping(&mut lp, 3, 4, &BTreeSet::new());
    assert_eq!(lp.peers[4].engine.core.role_now(&tids[2], &g), Some(Role::Read), "L2 applies nothing at V, M a reader");
    let _ = lp.peers[4].engine.upkeep_after_pass(&g).unwrap();
    assert!(!openable(&mut lp, 4, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, x)), "V re-sealed M at X's epoch, L2 void there");
    send_skipping(&mut lp, 1, 0, &BTreeSet::new());
    send_skipping(&mut lp, 3, 0, &BTreeSet::new());
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "M removed at A");
    let established = lp.peers[0].engine.epochs(&g).is_some_and(|e| e.read.is_established(&x) && e.read.secret(&x).is_some());
    assert!(!established, "X's epoch established at A, L2 void there");
    assert!(!removed_reader_reads(&mut lp, g, &tids, 4), "A encrypts under an epoch M opens");
}

// spec/keys.md §6 (Met: a name is met only where its write is judged as its rotator judged
// it): Q is admin of g through holder k (k's mint admin O2, 5). O2 lowers Q to write on k (D).
// Q, lacking D, removes admin P (1) from g (Rp); P, lacking Rp, removes reader M (2) (L). A (0)
// holds all: Rp applies nothing (Q a writer through k), L applies, and A rotates naming L. V (4,
// an admin) holds Rp, L and A's rotation, not D: Rp applies there, so L applies nothing and M
// is a reader. L named applied must not be met there by its commit alone: V would establish
// A's epoch and re-seal M at it.
#[test]
fn applied_name_void_elsewhere_through_holder() {
    let (mut lp, tids, g, dem) = through_holder();
    lp.peers[3].clock.advance(5_000);
    lp.peers[3].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.peers[1].clock.advance(10_000);
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    lp.sync(3, 0).unwrap();
    lp.sync(1, 0).unwrap();
    assert!(lp.peers[0].engine.core.role_now(&tids[1], &g).is_some(), "Rp applies nothing at A");
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "L applies at A");
    lp.peers[0].clock.advance(20_000);
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read]), &[]);
    let x = newest_read(&lp, 0, g).unwrap();
    send_skipping(&mut lp, 3, 4, &dem);
    send_skipping(&mut lp, 1, 4, &dem);
    send_skipping(&mut lp, 0, 4, &dem);
    assert!(lp.peers[4].engine.core.role_now(&tids[1], &g).is_none(), "Rp applies at V");
    assert_eq!(lp.peers[4].engine.core.role_now(&tids[2], &g), Some(Role::Read), "L applies nothing at V");
    let _ = lp.peers[4].engine.upkeep_after_pass(&g).unwrap();
    let opens = openable(&mut lp, 4, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, x));
    assert!(!(opens && removed_reader_reads(&mut lp, g, &tids, 4)), "A encrypts under its epoch, which V re-sealed to M");
}

/// The holder world of `applied_name_void_elsewhere_through_holder`: Q (3) admin
/// of g through k, O2 (5) lowering Q to write on k (D, returned), D at A (0) alone.
fn through_holder() -> (LocalPeer, Vec<Tid>, Tid, BTreeSet<osis_base::CommitId>) {
    let mut lp = synced(6);
    let tids: Vec<Tid> = (0..6).map(|i| lp.peers[i].engine.tid()).collect();
    let g = target_thing(&mut lp, 0);
    let k = sealable_actor(&mut lp, 5);
    lp.peers[5].engine.grant(&k, &tids[3], &grant(Role::Admin)).unwrap();
    lp.sync_all().unwrap();
    lp.grant_through(0, g, k, &grant(Role::Admin));
    for (i, r) in [(1, Role::Admin), (2, Role::Read), (4, Role::Admin)] {
        lp.peers[0].engine.grant(&g, &tids[i], &grant(r)).unwrap();
    }
    lp.sync_all().unwrap();
    let before = commit_ids(&mut lp, 5);
    lp.peers[5].engine.lower(&k, &Lowering { holder: tids[3], new: Some(grant(Role::Write)), retain: None }).unwrap();
    let dem: BTreeSet<_> = commit_ids(&mut lp, 5).difference(&before).copied().collect();
    lp.sync(5, 0).unwrap();
    (lp, tids, g, dem)
}

// spec/keys.md §6 (Met: a departs mark only where its commit's writes take): as
// `applied_name_void_elsewhere_through_holder`, Q (lacking D) lowers P to write (Dp)
// instead, and P's removal of M (L) carries its rotation, which names L by its departs mark. V,
// holding Dp, not D, judges L void (P a writer at its point) while P's rotation stands (a
// writer rotates read): the mark must not be met there by its commit alone.
#[test]
fn departs_mark_void_elsewhere_through_holder() {
    let (mut lp, tids, g, dem) = through_holder();
    lp.peers[3].clock.advance(5_000);
    lp.peers[3].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Write)), retain: None }).unwrap();
    lp.peers[1].clock.advance(10_000);
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[2], new: None, retain: None }).unwrap();
    let x = newest_read(&lp, 1, g).unwrap();
    lp.sync(3, 0).unwrap();
    lp.sync(1, 0).unwrap();
    assert_eq!(lp.peers[0].engine.core.role_now(&tids[1], &g), Some(Role::Admin), "Dp applies nothing at A");
    assert!(lp.peers[0].engine.core.role_now(&tids[2], &g).is_none(), "L applies at A");
    send_skipping(&mut lp, 3, 4, &dem);
    send_skipping(&mut lp, 1, 4, &dem);
    send_skipping(&mut lp, 0, 4, &dem);
    assert_eq!(lp.peers[4].engine.core.role_now(&tids[1], &g), Some(Role::Write), "Dp applies at V");
    assert_eq!(lp.peers[4].engine.core.role_now(&tids[2], &g), Some(Role::Read), "L applies nothing at V");
    let _ = lp.peers[4].engine.upkeep_after_pass(&g).unwrap();
    let opens = openable(&mut lp, 4, &[g], tids[2], BTreeSet::new()).contains(&(g, Role::Read, x));
    assert!(!(opens && removed_reader_reads(&mut lp, g, &tids, 4)), "A encrypts under P's epoch, which V re-sealed to M");
}

/// D (0's) whose admin is T, a thing minted with holder H, its epochs derived (granted past the writer rules); H's writers
/// W1 (1), W2 (2) read D; with a peer 3, it is a direct admin of D. D's rotator (0) has left.
/// (lp, H, T, D).
fn admin_through_a_thing_with_derived_epochs(n: usize) -> (LocalPeer, Tid, Tid, Tid) {
    let mut lp = synced(n);
    let (o, w1, w2) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
    let h = sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&h, &w1, &grant(Role::Write)).unwrap();
    lp.peers[0].engine.grant(&h, &w2, &grant(Role::Write)).unwrap();
    let t = {
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, h);
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        t
    };
    let d = sealable_actor(&mut lp, 0);
    lp.peers[0].engine.grant(&d, &w1, &grant(Role::Read)).unwrap();
    lp.peers[0].engine.grant(&d, &w2, &grant(Role::Read)).unwrap();
    if n > 3 {
        let a = lp.peers[3].engine.tid();
        lp.peers[0].engine.grant(&d, &a, &grant(Role::Admin)).unwrap();
    }
    lp.peers[0]
        .engine
        .run(|tx| {
            let mut m = Mutation::new();
            crate::flows::put_grant(&mut m, d, t, &grant(Role::Admin))?;
            tx.core.faults.skip_writer_rules = true;
            let c = crate::engine::Engine::commit_tx(tx, m);
            tx.core.faults.skip_writer_rules = false;
            c.map(|_| ())
        })
        .unwrap();
    lp.peers[0].engine.lower(&d, &Lowering { holder: o, new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    (lp, h, t, d)
}

// spec/keys.md §11 (Encrypting under: a current epoch whose secret the node lacks, ordered
// after a departure, is the rotators' boxed at it to judge): rotations stop once every epoch is
// covered where it is read. D's admins are A (direct) and T, a thing minted with holder H, its epochs derived (no
// keyset: every rotation leaves it out); H's writers W1, W2 read D directly, so each may rotate
// D's write role and holds only the write epochs it makes. D's rotator leaves; W1 rotates. Each
// write epoch boxes A, which judges it; W2, lacking W1's, rotated, then W1, lacking W2's, for good.
#[test]
fn a_rotator_lacking_an_epoch_leaves_it_to_its_readers() {
    let (mut lp, _, _, d) = admin_through_a_thing_with_derived_epochs(4);
    let rounds = |lp: &mut LocalPeer| {
        let mut made = 0;
        for i in [1, 2, 3] {
            made += lp.peers[i].engine.ensure_rotated(&d).unwrap().0.commits.len();
            lp.sync_all().unwrap();
        }
        made
    };
    assert!(rounds(&mut lp) >= 1, "the rotator's departure is rotated");
    let later: usize = (0..3).map(|_| rounds(&mut lp)).sum();
    assert_eq!(later, 0, "rotations go on once every epoch is covered where it is read");
}

/// What W (peer 1) serves of `g`'s `secrets.0` (`flows::secrets_in`), and a decode of the state it
/// holds, read past every memo.
fn served_secrets(lp: &mut LocalPeer, g: Tid) -> (std::sync::Arc<ct::Secrets>, ct::Secrets) {
    lp.peers[1]
        .engine
        .run(|tx| {
            let kept = crate::flows::secrets_in(tx, &g)?;
            let ak = crate::flows::ak("secrets.0")?;
            let fresh = osis_base::memo::unrecorded(|| -> crate::error::Result<ct::Secrets> { Ok(tx.state(&g, &ak)?.and_then(osis_crdt::Fragment::read).and_then(|v| crate::engine::secrets::secrets_value(&v)).unwrap_or_default()) })?;
            Ok((kept, fresh))
        })
        .unwrap()
}

// spec/keys.md §15 (Lost access; No secret taken back): the account A of a node is G's
// one admin and leaves it. The node follows G (a locator of it redeemed), so G's grants count
// here, and A's `holds.0` still names G, so the node keeps G's role commits: it holds G by no
// role, so none of G's secrets, though its boxes to A open by A's. Its store loaded afresh says
// the same, rebuilt from the commit records too (`check_index`). Fails when the rebuild reads
// G's `secrets.0` before its re-judge settles the leave: A then still
// reads as G's admin, and the boxes give back what the node dropped.
#[test]
fn a_left_thing_stays_without_secrets_when_rebuilt() {
    let (mut lp, acc) = LocalPeer::one_account(1, 0, T0).unwrap();
    let a = acc.thing;
    let e = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let g = e.new_thing(&mut m, a);
    m.op(a, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(osis_base::Value::Strong(g)) }).unwrap();
    e.commit(m).unwrap();
    // G's own secrets, boxed to A
    e.grant(&g, &a, &grant(Role::Admin)).unwrap();
    let on_g: Vec<_> = e.commit_ids().into_iter().filter(|c| e.header(c).is_some_and(|h| h.aspects.iter().any(|x| x.tid == g))).collect();
    let pks: Vec<_> = on_g.iter().map(|c| e.package(c).unwrap().unwrap()).collect();
    e.core.followed_links.insert(g, None, None);
    e.leaving_adminless(|e| e.lower(&g, &Lowering { holder: a, new: None, retain: None })).unwrap();
    for c in e.waiting_removals().iter() {
        e.removal_done(c).unwrap();
    }
    // its own commits back, as G's unit brings them: no other peer holds them to trim
    for pk in &pks {
        lp.deliver_any(0, pk).unwrap();
    }
    let e = &mut lp.peers[0].engine;
    assert!(e.core.ix.secrets.get(&g).is_none_or(|x| !x.holds_any()), "no secret of G held once left");
    e.check_index();
}

// spec/keys.md §15 (Lost access), spec/keys.md §4 Boxes: what this node serves of a thing's
// `secrets.0` is the state it holds, whatever route a held commit comes again by. Writer W (1),
// restarted (its rows present with no stamp of their own), reads its secrets of `g`, leaves `g`
// (a self-removal), drops them once A holds it (`removal_done`: forgetting rebuilds the state
// to nothing) and is handed every commit of A's again, the grant included: each read gives what
// a decode of the state gives, after a restart too.
#[test]
fn a_held_grant_again_after_a_self_removal_serves_the_state_held() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Write)]);
    let pks = lp.packages_for(0, 1).unwrap();
    lp.peers[1].restart(0).unwrap();
    let (before, _) = served_secrets(&mut lp, g);
    assert!(before.boxes.keys().any(|b| b.holder == osis_base::Weak(tids[1])), "W's boxes held");
    lp.peers[1].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    let waiting = lp.peers[1].engine.waiting_removals();
    assert!(!waiting.is_empty(), "the self-removal waits");
    for c in waiting.iter() {
        lp.peers[1].engine.removal_done(c).unwrap();
    }
    assert!(lp.peers[1].engine.epochs(&g).is_none_or(|e| e.read.held().next().is_none()), "W's secrets dropped");
    for pk in &pks {
        let _ = lp.peers[1].receive(&pk.bytes, pk.blobs.clone());
        let (kept, fresh) = served_secrets(&mut lp, g);
        assert_eq!(*kept, fresh, "served after a held commit came again");
    }
    lp.peers[1].restart(1).unwrap();
    let (kept, fresh) = served_secrets(&mut lp, g);
    assert_eq!(*kept, fresh, "served after a restart");
}

// spec/keys.md §15 (No secret taken back), spec/keys.md §9 (Reading-only secrets: a
// secret learned only from an invalid commit, its history boxes too): admin A removes admin W, and W, unaware, rotates G.
// A's removal arrives: it strips W's rotation's entries and keeps W's view of G as it was (W's
// roles give it nothing). A grants W read again: W's view of G is then what its store loaded
// afresh gives (its own epoch with no history: `check_index`). Fails when a role kept out is
// read again only for a secret it kept out (W's history from its own rotation stays).
#[test]
fn a_role_kept_out_is_read_again_once_given() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Admin)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    rotate_leaving_out(&mut lp, 1, g, &BTreeSet::from([Role::Read]), &[]);
    lp.sync(0, 1).unwrap();
    lp.peers[0].engine.grant(&g, &tids[1], &grant(Role::Read)).unwrap();
    lp.sync(0, 1).unwrap();
    lp.peers[1].engine.check_index();
}

// spec/keys.md §14 (Complete pass: a `keys.0` commit of a holder the thing's re-seal
// trigger then names): node 1 reads peer 0's thing g. Node 1 re-keys itself (a rotation of its
// node thing, writing its `keys.0`): boxed at g's current epoch, it is no re-seal candidate there,
// so its keyset's arrival makes no pass of g due at peer 0 (a holder named on many things re-keys
// at no cost to them). Left out of g's next epoch, its next keyset's arrival makes one due.
#[test]
fn a_holders_keyset_makes_a_pass_due_only_where_it_is_left_out() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Read)]);
    let m = tids[1];
    let rekey = |lp: &mut LocalPeer| {
        let before = commit_ids(lp, 1);
        lp.peers[1].engine.rotate_leaving_out(&m, &[Role::Read], &[]).unwrap().expect("a re-key");
        let made: Vec<osis_base::CommitId> = commit_ids(lp, 1).difference(&before).copied().collect();
        assert!(made.iter().any(|c| lp.peers[1].engine.header(c).is_some_and(|h| h.aspects.iter().any(|a| a.tid == m && a.ak.as_str() == "keys.0"))), "the re-key writes m's keys.0");
        lp.sync(1, 0).unwrap();
    };
    let at = |lp: &LocalPeer| lp.peers[0].engine.role_arrival(&g);
    let before = at(&lp);
    rekey(&mut lp);
    assert_eq!(at(&lp), before, "m boxed at g's epoch: no pass of g due");
    rotate_leaving_out(&mut lp, 0, g, &BTreeSet::from([Role::Read]), &[1]);
    let before = at(&lp);
    rekey(&mut lp);
    assert!(at(&lp) > before, "m left out of g: its keyset's arrival makes a pass of g due");
}

// spec/keys.md §15 (Lost access; No secret taken back), spec/keys.md §10 (Covers): B
// grants N read, A (not knowing it) rotates read boxing N while B removes N, and the authors
// settle (A rotating again leaving N out). N receives it all in order, or with `g`'s creation,
// keyset and B's admin grant last: then everything else waits, and N's grant applies in the same
// release as its removal, after rotations that removed its read boxes and left its sync boxes, so
// N reads only sync secrets while briefly a reader. Either way N holds no secret of `g`: those
// sync secrets, held alone, cover no departure of N's, so its lost access drops them (failed: a
// node holding sync secrets alone was judged by no role, so N kept them).
#[test]
fn a_removed_reader_holds_nothing_in_either_arrival_order() {
    use Step::*;
    let mut w = Arrival::play(&[GrantN(1), Sync(1, 0), RemoveN(1), Rotate(0), Sync(0, 1)]);
    assert!(!w.n_in, "N removed");
    let cut = w.first_g + 3;
    for (name, order) in [("in order", (0..w.all.len()).collect::<Vec<_>>()), ("g's first commits last", (cut..w.all.len()).chain(0..cut).collect())] {
        let got = w.deliver(&order);
        let held: Vec<_> = w.held(&got, 3).into_iter().map(|k| (k.1, k.2.n())).collect();
        assert!(held.is_empty(), "{name}: N holds {held:?}");
    }
}

// spec/keys.md §15 Lost access (What a drop took comes back only by a box applied valid): peer
// 1, lowered from write to read on `g`, drops its write secrets; re-granted write, it takes the
// newest again from the grant's box, live and loaded afresh. Fails where a seal of the drop holds
// back a valid box.
#[test]
fn a_lowered_writer_regranted_takes_its_secrets_again() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Write)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: Some(grant(Role::Read)), retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert!(!holds_role(&lp, 1, g, Role::Write), "lowered, it holds write secrets");
    lp.peers[0].engine.grant(&g, &tids[1], &grant(Role::Write)).unwrap();
    lp.sync_all().unwrap();
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    let new = lp.peers[0].engine.epochs(&g).unwrap().write.newest().unwrap();
    for at in ["live", "reload"] {
        if at == "reload" {
            lp.peers[1].engine.reload().unwrap();
        }
        assert!(lp.peers[1].engine.epochs(&g).unwrap().write.get(&new).is_some_and(|i| i.checked().is_some()), "{at}: re-granted, it lacks the newest write secret");
    }
    lp.peers[1].engine.check_index();
}

// spec/keys.md §15 When it learns it (reading-only secrets from a pending commit are no loss):
// reader peer 1 gets peer 2's write grant on `g` before the grant making peer 2 admin (pending),
// its box giving write for reading. Nothing drops: it is no lowering. Once the rest arrives it
// holds write. Fails with every secret above the role counted (`holds_counted`): a reader
// granted write drops the grant's secret as lowered.
#[test]
fn a_readers_pending_write_grant_is_no_lowering() {
    let (mut lp, g, tids) = granted(3, &[(1, Role::Read)]);
    lp.peers[0].engine.grant(&g, &tids[2], &grant(Role::Admin)).unwrap();
    lp.sync(0, 2).unwrap();
    let done = lp.peers[2].engine.grant(&g, &tids[1], &grant(Role::Write)).unwrap();
    let last = *done.commits.last().unwrap();
    let pk = lp.packages_for(2, 1).unwrap().into_iter().find(|pk| pk.id == last).unwrap();
    lp.peers[1].receive(&pk.bytes, pk.blobs.clone()).unwrap();
    assert!(lp.peers[1].engine.pending().iter().any(|(c, _)| *c == last), "the grant waits");
    let reading = |lp: &LocalPeer| lp.peers[1].engine.epochs(&g).is_some_and(|e| e.write.epochs().any(|(k, _)| e.write.is_reading_only(k)));
    assert!(reading(&lp), "its box gives write for reading");
    assert!(!lp.peers[1].engine.lost_due(&g).unwrap(), "judged lowered");
    assert!(lp.peers[1].engine.drop_lost_secrets().unwrap().is_empty(), "dropped as lowered");
    assert!(reading(&lp), "the pending box's secret went");
    lp.sync_all().unwrap();
    assert_eq!(lp.peers[1].engine.role_on(&g).unwrap(), Some(Role::Write));
    assert!(lp.peers[1].engine.epochs(&g).is_some_and(|e| e.write.held().next().is_some()), "granted write, it holds no write secret");
    lp.peers[1].engine.check_index();
}

// spec/sync-judgement.md §3 (outside the required set: a part that may hold a strong, header
// only), spec/keys.md §15 Lost access: peer 1, removed from sync on `g`, keeps `g`'s role parts
// but `secrets.0`, which it holds as headers only with no sync secret to open them. A role-class
// part holds no strong, so `g`'s thing unit stays settled and what is outside it still leaves
// (failed: unsettled for good, a pending certificate copy's commit stayed, world seed 54967349190).
#[test]
fn a_thing_whose_secrets_went_with_its_sync_is_settled() {
    let (mut lp, g, tids) = granted(2, &[(1, Role::Sync)]);
    lp.peers[0].engine.lower(&g, &Lowering { holder: tids[1], new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    assert!(lp.peers[1].engine.unit_settled(&crate::sync::Unit::thing(g)).unwrap());
}

// streams' want at a node keeping S in a blind store (`unread_wrap_opens`) wants a role entry
// by its wrap exactly where `take_unread_entry` takes it so: one opened before (under S's thing
// unit) gives nothing new, so neither wants nor takes it by its wrap. Fails if the want reads
// the wrap alone: it wants a take that refuses, never judged again.
#[test]
fn a_role_entry_opened_before_is_wanted_by_its_wrap_no_more() {
    let mut lp = synced(2);
    let g = target_thing(&mut lp, 0);
    let h = lp.peers[1].engine.tid();
    lp.peers[0].engine.grant(&g, &h, &grant(Role::Sync)).unwrap();
    lp.sync_all().unwrap();
    let c = *lp.peers[0].engine.grant(&g, &h, &ct::Grant { may_grant: true, ..grant(Role::Sync) }).unwrap().commits.last().expect("a role commit");
    let pk = lp.sealed(0, &[c]).unwrap().pop().expect("sealed");
    let e = &pk.entries[0];
    let wrap = e.wraps.iter().find(|(t, _)| *t == g).expect("a wrap for g").1;
    let b = &mut lp.peers[1].engine;
    let (thing, kept) = (crate::sync::Unit::thing(g), crate::sync::Unit::kept(g));
    assert!(b.unread_wrap_opens(&thing, &e.id, &wrap).unwrap(), "its wrap opens at the store");
    let o = b.take_unread_entry(&thing, &e.id, &wrap, &e.blob, &[]).unwrap();
    assert!(matches!(o, crate::sync::Opened::Commit(x, _) if x == c), "taken under g's thing unit: {o:?}");
    let o = b.take_unread_entry(&kept, &e.id, &wrap, &e.blob, &[]).unwrap();
    assert!(matches!(o, crate::sync::Opened::NotOpen), "not taken again by its wrap: {o:?}");
    assert!(!b.unread_wrap_opens(&kept, &e.id, &wrap).unwrap(), "so not wanted by its wrap");
}
