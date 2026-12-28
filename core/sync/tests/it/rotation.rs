//! What a device removed from an account costs its other nodes, and those they share with
//! (spec/sync-opens.md §2 Proof): the account's keys rotate, and its permissions unit moves at every
//! node that syncs it. And what a peer that does not take a thing up is sent. Counted at n and 10n
//! things, never timed.

use crate::harness::Step::*;
use crate::harness::history::{Gives, world_of};
use crate::harness::{World, fixture_with, play};
use osis_engine::sync::Unit;
use std::collections::BTreeMap;

type Frames = BTreeMap<(usize, usize, &'static str), (u64, u64)>;

/// Node 0's account has `n` things, each read by node 1's account too, and nodes 2 and 4 beside node 0; quiet.
/// The node to remove.
fn account(n: usize) -> (World, usize) {
    fixture_with(&format!("rotation {n}"), || {
        let mut w = world_of(0, 2, 3);
        w.cap = crate::harness::WIDE_CAP;
        let gone = w.pair(0);
        let steps: Vec<_> = std::iter::once(Run).chain((0..n).flat_map(|k| [New(0), Grant(0, k, 1, Gives::Reads)])).chain([Run]).collect();
        play(&mut w, &steps);
        (w, gone)
    })
}

/// Removing it: the frames sent between the others, the blobs they fetched and those of them they had, and the
/// deliveries.
fn removal(n: usize) -> (Frames, usize, usize, u64) {
    let (mut w, gone) = account(n);
    let before = w.net.frames.clone();
    let held: BTreeMap<usize, Vec<osis_base::BlobId>> = [0, 1, 2].map(|i| (i, all(&w, i))).into();
    w.net.count_fetched = true;
    w.net.fetched.clear();
    let d = w.deliveries;
    play(&mut w, &[Unpair(0, gone), Run]);
    let t = w.history.things[0].0;
    for i in [0, 1, 2] {
        assert!(w.engine(i).opens_key(&t), "node {i} reads on");
        assert!(w.store(i).holding(&Unit::thing(t)).is_some());
    }
    let mut frames = w.net.frames.clone();
    for (k, v) in &before {
        let e = frames.get_mut(k).unwrap();
        (e.0, e.1) = (e.0 - v.0, e.1 - v.1);
    }
    frames.retain(|k, v| v.0 > 0 && k.0 != gone && k.1 != gone);
    let again = w.net.fetched.iter().filter(|((_, to), _)| *to != gone).flat_map(|((_, to), m)| m.keys().filter(|b| held[to].contains(b)).collect::<Vec<_>>()).count();
    let fetched = w.net.fetched.iter().filter(|((_, to), _)| *to != gone).map(|(_, m)| m.len()).sum();
    (frames, fetched, again, w.deliveries - d)
}

fn all(w: &World, i: usize) -> Vec<osis_base::BlobId> {
    w.store(i).syncs().into_keys().flat_map(|s| w.store(i).entries(&s).unwrap()).map(|e| e.blob).collect()
}

// spec/sync-opens.md §2 Proof, §3: the account's other nodes, and whoever it shares with, count its nodes as
// it by its roster, so its keys changing takes nothing back and asks nothing again: as many messages with 20
// things as with 2, no unit named again, and nothing fetched that was held.
#[test]
fn a_removed_device_costs_the_others_the_same_at_n_and_10n() {
    let (small, large) = (removal(2), removal(20));
    // messages, and units named in them: a name is 33 bytes, the rest of a message a position whose width grows
    let units = |f: &Frames| f.iter().filter(|(k, _)| k.2 == "Units").map(|(_, v)| (v.0, v.1 / 33)).fold((0, 0), |a, v| (a.0 + v.0, a.1 + v.1));
    assert_eq!((small.2, large.2), (0, 0), "blobs fetched that were held");
    assert!(large.3 <= small.3 + small.3 / 10, "deliveries: {} at n, {} at 10n", small.3, large.3);
    assert!(units(&large.0) <= units(&small.0), "units named: {:?} at n, {:?} at 10n", units(&small.0), units(&large.0));
}

// promise: work-proportional
// spec/sync-judgement.md Properties (One permissions unit per actor): a grant inside an actor and its lowering write the
// actor's permissions unit alone, so they cost whoever syncs what it reads the same with 20 things as with 2.
#[test]
fn a_change_inside_an_actor_costs_the_same_at_n_and_10n() {
    let change = |n| {
        let (mut w, _) = account(n);
        let (a, key) = (w.node(0).account.unwrap(), osis_crypto::KeyActor::from_seed(&osis_crypto::Secret32::from_bytes([9; 32])));
        let g = |r| osis_schema::core_types::Grant { keys: Some(key.keys().clone()), ..crate::harness::grant(r) };
        let who = osis_base::Actor::Key(key.id());
        let (d, sent) = (w.deliveries, w.net.between.clone());
        w.write(0, |e| e.grant(&a, who, &g(osis_base::Role::Write))).unwrap();
        w.run();
        w.write(0, |e| e.lower(&a, &osis_engine::flows::Lowering { actor: who, new: Some(g(osis_base::Role::Read)), retain: None })).unwrap();
        w.run();
        assert_eq!(w.engine(1).roster(&a)[&who].role, osis_base::Role::Read, "node 1 has it by the unit");
        let bytes: u64 = w.net.between.iter().map(|(k, v)| v - sent.get(k).copied().unwrap_or(0)).sum();
        (w.deliveries - d, bytes)
    };
    let (small, large) = (change(2), change(20));
    assert!(large.0 <= small.0 + small.0 / 10 && large.1 <= small.1 + small.1 / 10, "deliveries and bytes: {small:?} at n, {large:?} at 10n");
}

// spec/sync-opens.md §6 Show: a grantee told of nothing looks to the granter like one that refuses the thing
// for not knowing the granter's role: it is shown what gives the granter its role once, and nothing more
// of it on any later connection.
#[test]
fn one_untold_of_a_grant_is_shown_it_once() {
    let mut w = world_of(0, 3, 3);
    let (a0, a1) = (w.node(0).account.unwrap(), w.node(1).account.unwrap());
    play(&mut w, &[New(0), New(2), Run]);
    let second = w.history.things[1].0;
    w.told(2, second, a0, &crate::harness::grant(osis_base::Role::Admin)).unwrap();
    play(&mut w, &[Strong(0, None, 1), Run]);
    let shows = |w: &World| w.net.frames.iter().filter(|(k, _)| k.2 == "Show").fold((0, 0), |(n, b), (_, v)| (n + v.0, b + v.1));
    let before = shows(&w).0;
    for k in [0, 1] {
        let t = w.history.things[k].0;
        w.grants(0, t, a1, &crate::harness::grant(osis_base::Role::Read)).unwrap();
    }
    w.run();
    let told = shows(&w);
    assert!(told.0 > before, "shown what gives node 0 its roles");
    for _ in 0..4 {
        play(&mut w, &[Cut(0, 1), Run]);
    }
    assert_eq!(shows(&w), told, "reconnects show nothing again");
    assert!(w.history.things.iter().all(|(t, _)| !w.store(1).syncs().contains_key(&Unit::thing(*t))), "held only once a strong or a locator names it");
}
