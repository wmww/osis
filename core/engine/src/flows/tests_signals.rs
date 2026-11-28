//! Grant signals (spec/sync-inbox.md §5 Grant signal): what a held one brings, and under which sync IDs.

#![allow(clippy::unwrap_used)]
use crate::local_peer::LocalPeer;
use crate::rotation::tests::{grant, synced};
use crate::Mutation;
use osis_base::{Ak, Role, SyncId, Tid, Value};
use osis_schema::RawKey;
use osis_schema::core_types as ct;

/// An independent thing peer `i` makes and holds alone, enabling the inbox signals when `inbox`.
fn own_thing(lp: &mut LocalPeer, i: usize, inbox: bool) -> Tid {
    let me = lp.peers[i].engine.tid();
    let mut m = Mutation::new();
    let t = lp.peers[i].engine.new_thing(&mut m, me);
    if inbox {
        let mut setting = ct::RetentionSetting::default();
        setting.take_inbox_signals();
        m.set(t, &ct::RETENTION, &setting).unwrap();
    }
    lp.peers[i].commit(m).unwrap();
    lp.peers[i].engine.make_independent(&t).unwrap();
    lp.hold_at(i, t);
    t
}

/// Peer `i` fires a grant signal on `inbox` naming `x` under `s`, telling `holder` (as anyone
/// holding the inbox's card may, the values its own), and takes it.
fn signal(lp: &mut LocalPeer, i: usize, inbox: Tid, x: Tid, s: SyncId, holder: Tid) {
    let v = osis_schema::codec::rt::struct_value(vec![(0, Value::Weak(x)), (1, Value::Bytes(s.0.to_vec())), (2, Value::List(vec![])), (3, Value::Bytes(holder.as_bytes().to_vec()))]);
    let mut m = Mutation::new();
    m.op(inbox, &Ak::new(super::inbox::GRANT_FIRE).unwrap(), osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Set(v) }).unwrap();
    lp.peers[i].commit(m).unwrap();
    lp.peers[i].engine.take_carried().unwrap();
}

/// Peer `i` sets `inbox`'s retention: keeping its signals, its history holding their targets
/// (`Some(holds)`), or keeping none (`None`); and takes what moved.
fn set_inbox(lp: &mut LocalPeer, i: usize, inbox: Tid, holds: Option<bool>) {
    let mut setting = ct::RetentionSetting::default();
    if let Some(holds) = holds {
        setting.take_inbox_signals();
        setting.history_holds_targets = holds;
    }
    let mut m = Mutation::new();
    m.set(inbox, &ct::RETENTION, &setting).unwrap();
    lp.peers[i].commit(m).unwrap();
    lp.peers[i].engine.take_carried().unwrap();
}

/// The things peer `i` syncs under `s` (none: `s` is not in its sync set).
fn synced_under(lp: &mut LocalPeer, i: usize, s: &SyncId) -> Option<std::collections::BTreeSet<Tid>> {
    lp.peers[i].engine.sync_holder(s).unwrap().map(|(ts, _)| ts)
}

// spec/sync-inbox.md §5 (Grant signal), spec/sync-hostile.md (a forged signal names a sync ID that
// gives nothing), spec/sync-ids.md §4 (Owner): peer 1 holds two signals naming X, one by X's own
// sync ID, one by another (a forger's: anyone holding the holder's card fires one), in either
// order. X is followed under both, before and after a restart. A third naming X by the sync ID of
// a thing peer 1 owns (its inbox), and a `sync.0` of another thing of peer 1's recording X's
// sync ID, change nothing: the inbox's sync ID stays its own alone, and X's stays followed. Fails
// with the newest signal's sync ID displacing the other, or with a sync ID any other thing
// records counted as that thing's.
#[test]
fn a_signals_sync_id_is_never_displaced_spec_sync_inbox_5() {
    for forged_last in [false, true] {
        let mut lp = synced(2);
        let n = lp.peers[1].engine.tid();
        let x = own_thing(&mut lp, 0, false);
        let own = lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID");
        let forged = SyncId([7; 16]);
        let inbox = own_thing(&mut lp, 1, true);
        let order = if forged_last { [own, forged] } else { [forged, own] };
        for s in order {
            signal(&mut lp, 1, inbox, x, s, n);
        }
        let inbox_s = lp.peers[1].engine.sync_id_of(&inbox).unwrap().expect("the inbox's sync ID");
        signal(&mut lp, 1, inbox, x, inbox_s, n);
        // a thing of peer 1's whose `sync.0` records X's sync ID (its admins' word, judged by
        // the owner rule: no step of it bears a key of that thing's)
        let z = own_thing(&mut lp, 1, false);
        let sync_ak = Ak::new("sync.0").unwrap();
        let read = |lp: &mut LocalPeer, i: usize, t: &Tid| ct::SYNC.decode(&lp.peers[i].engine.get(t, &sync_ak).unwrap().expect("a sync.0")).unwrap();
        let mut zs = read(&mut lp, 1, &z);
        zs.extend(read(&mut lp, 0, &x));
        let mut m = Mutation::new();
        m.set(z, &ct::SYNC, &zs).unwrap();
        lp.peers[1].commit(m).unwrap();
        for restart in [false, true] {
            if restart {
                lp.peers[1].restart(5).unwrap();
                lp.peers[1].engine.take_carried().unwrap();
            }
            let at = format!("forged last {forged_last}, restart {restart}");
            assert_eq!(synced_under(&mut lp, 1, &own), Some([x].into()), "{at}: X followed under its own sync ID");
            assert_eq!(synced_under(&mut lp, 1, &forged), Some([x].into()), "{at}: and the forged one");
            assert_eq!(synced_under(&mut lp, 1, &inbox_s), Some([inbox].into()), "{at}: the inbox's sync ID its own alone");
        }
    }
}

// spec/sync-inbox.md §5 (Grant signal: its values a sync-only cut under the inbox), spec/data-model.md
// §8 (Held history: a weak there brings its target's stub): a signal telling G of X is followed while the inbox's history holds its fire,
// whatever became of the grant it told of: once G's grant on X is removed, X's stub stays (its
// role entries, showing G none); once the inbox's setting holds no targets, X is let go. Fails
// with a signal judged by the state of the grant it tells of.
#[test]
fn a_signals_stub_lasts_while_its_fire_is_held_spec_sync_inbox_5() {
    let mut lp = synced(2);
    let n = lp.peers[1].engine.tid();
    let x = own_thing(&mut lp, 0, false);
    let g = own_thing(&mut lp, 0, false);
    let s = lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID");
    lp.peers[0].engine.grant(&g, &n, &grant(Role::Read)).unwrap();
    lp.hold_at(1, g);
    let inbox = own_thing(&mut lp, 1, true);
    lp.peers[0].engine.grant(&x, &g, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    signal(&mut lp, 1, inbox, x, s, g);
    lp.sync_all().unwrap();
    lp.peers[1].engine.take_carried().unwrap();
    assert_eq!(synced_under(&mut lp, 1, &s), Some([x].into()), "X followed");
    lp.peers[0].engine.lower(&x, &super::Lowering { holder: g, new: None, retain: None }).unwrap();
    lp.sync_all().unwrap();
    lp.peers[1].engine.take_carried().unwrap();
    assert_eq!(lp.peers[1].engine.core.keyed_role_now(&g, &x), None, "the removal held");
    lp.peers[1].engine.role_duties().unwrap();
    lp.peers[1].engine.drop_lost_secrets().unwrap();
    lp.peers[1].engine.take_carried().unwrap();
    assert_eq!(synced_under(&mut lp, 1, &s), Some([x].into()), "the fire held: X still followed");
    set_inbox(&mut lp, 1, inbox, Some(false));
    assert_eq!(synced_under(&mut lp, 1, &s), None, "the inbox holds no targets: X let go");
}

// spec/sync-inbox.md §5 (Grant signal: its fire's weak brings its thing's stub), spec/sync-set.md
// §2 (Stubs): peer 1's inbox holds a strong to X, which brings nothing (peer 1 holds no secret of
// X), and a signal naming X. The fire's weak brings X's stub all the same: X is followed. Fails
// with the inbox's references to X judged as the strong alone.
#[test]
fn a_signals_weak_brings_its_stub_beside_a_strong_spec_sync_inbox_5() {
    let mut lp = synced(2);
    let n = lp.peers[1].engine.tid();
    let x = own_thing(&mut lp, 0, false);
    let s = lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID");
    let inbox = own_thing(&mut lp, 1, true);
    let mut m = Mutation::new();
    m.op(inbox, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(Value::Strong(x)) }).unwrap();
    lp.peers[1].commit(m).unwrap();
    assert_eq!(synced_under(&mut lp, 1, &s), None, "the strong alone: X not followed");
    signal(&mut lp, 1, inbox, x, s, n);
    assert_eq!(synced_under(&mut lp, 1, &s), Some([x].into()), "the fire's weak: X followed");
    set_inbox(&mut lp, 1, inbox, Some(false));
    assert_eq!(synced_under(&mut lp, 1, &s), None, "the inbox holds no targets: the strong alone again");
}

// spec/sync-inbox.md §5 (Grant signal: its values read while its fire is held valid): X is named
// by two signals, one on inbox A by a forged sync ID, one on inbox B by its own. Once A keeps no
// signals, its fire goes and so does the sync ID it named: X stays followed under its own alone.
// Fails with a signal's values kept past its fire.
#[test]
fn a_signals_values_go_with_its_fire_spec_sync_inbox_5() {
    let mut lp = synced(2);
    let n = lp.peers[1].engine.tid();
    let x = own_thing(&mut lp, 0, false);
    let own = lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID");
    let forged = SyncId([7; 16]);
    let (a, b) = (own_thing(&mut lp, 1, true), own_thing(&mut lp, 1, true));
    signal(&mut lp, 1, a, x, forged, n);
    signal(&mut lp, 1, b, x, own, n);
    assert_eq!(synced_under(&mut lp, 1, &forged), Some([x].into()), "X followed under the forged sync ID");
    set_inbox(&mut lp, 1, a, None);
    assert_eq!(synced_under(&mut lp, 1, &forged), None, "A's fire gone: its sync ID with it");
    assert_eq!(synced_under(&mut lp, 1, &own), Some([x].into()), "X followed under its own by B's");
}

// spec/sync-inbox.md §5 (Grant signal: its values give no role), spec/sync-set.md §2 (Stubs: the
// holders a sync-only cut names are chain holders only where the unit holds sync): a signal on
// peer 1's inbox names X and holder G; another, on an inbox holding no targets, names G by its
// sync ID. The inbox's unit holds no role on X by the signal, so G is no chain holder of it and
// is not followed; and the signal is logged under the inbox's sync ID as no sync-only cut. Fails
// with a signal's values counted as a cut's role, or logged as a cut.
#[test]
fn a_signals_values_give_no_role_and_are_logged_as_no_cut_spec_sync_inbox_5() {
    let mut lp = synced(2);
    let n = lp.peers[1].engine.tid();
    let x = own_thing(&mut lp, 0, false);
    let g = own_thing(&mut lp, 0, false);
    let (s, gs) = (lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID"), lp.peers[0].engine.sync_id_of(&g).unwrap().expect("G's sync ID"));
    let inbox = own_thing(&mut lp, 1, true);
    let bare = own_thing(&mut lp, 1, true);
    set_inbox(&mut lp, 1, bare, Some(false));
    signal(&mut lp, 1, bare, g, gs, n);
    signal(&mut lp, 1, inbox, x, s, g);
    assert_eq!(synced_under(&mut lp, 1, &s), Some([x].into()), "X's stub by the fire's weak");
    assert_eq!(synced_under(&mut lp, 1, &gs), None, "G no chain holder: the signal gives no role");
}

// spec/sync-inbox.md §5 (Grant signal: core reads the values of a fire it holds valid), spec/permissions.md
// §4 (Stub: a sync-only cut is logged by a reader holding the thing's role entries): X grants
// peer 1's inbox sync, so peer 1 logs X's sync-only cut under the inbox's sync ID; a signal on the
// inbox names X by a forged sync ID. What the inbox's sync ID carries names X by its own sync ID
// alone. Fails with a signal's values logged as a cut.
#[test]
fn a_signals_values_are_logged_as_no_cut_spec_sync_inbox_5() {
    let mut lp = synced(2);
    let n = lp.peers[1].engine.tid();
    let x = own_thing(&mut lp, 0, false);
    let s = lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID");
    let forged = SyncId([7; 16]);
    let inbox = own_thing(&mut lp, 0, true);
    lp.peers[0].engine.grant(&inbox, &n, &grant(Role::Write)).unwrap();
    lp.peers[0].engine.grant(&x, &inbox, &grant(Role::Sync)).unwrap();
    lp.sync_all().unwrap();
    lp.hold_at(1, inbox);
    lp.sync_all().unwrap();
    signal(&mut lp, 1, inbox, x, s, inbox);
    lp.sync_all().unwrap();
    lp.peers[1].engine.take_carried().unwrap();
    signal(&mut lp, 1, inbox, x, forged, n);
    let inbox_s = lp.peers[1].engine.sync_id_of(&inbox).unwrap().expect("the inbox's sync ID");
    let carried = lp.peers[1].engine.sync_cuts_carried(&inbox_s).unwrap();
    let ids: Vec<SyncId> = carried.values().filter(|(_, c)| c.thing == x).map(|(_, c)| c.sync_id).collect();
    assert_eq!(ids, [s], "X's cut logged under the inbox, by its own sync ID alone");
}

// spec/sync-opens.md §4 (tests: the holder a held grant signal naming S names), spec/sync-inbox.md
// §5: G, a public thing peer 1 reads holding no grant on it, is the holder a signal naming X
// names. Before peer 1 holds any of X's role entries, G is a claimant of X's sync ID (its claim
// keys tested at X's head). Fails with a signal's holder named to the node by nothing.
#[test]
fn a_signals_holder_is_a_claimant_spec_sync_opens_4() {
    let mut lp = synced(2);
    let x = own_thing(&mut lp, 0, false);
    let g = own_thing(&mut lp, 0, false);
    let s = lp.peers[0].engine.sync_id_of(&x).unwrap().expect("X's sync ID");
    lp.peers[0].engine.grant(&g, &Tid::PUBLIC, &grant(Role::Read)).unwrap();
    lp.sync_all().unwrap();
    lp.hold_at(1, g);
    lp.sync_all().unwrap();
    assert!(lp.peers[1].engine.core.epochs(&g).is_some(), "peer 1 holds G's keys");
    let inbox = own_thing(&mut lp, 1, true);
    let claimant = |lp: &mut LocalPeer| lp.peers[1].engine.claimants(&s, &[x]).keys.iter().any(|(h, _)| *h == Some(g));
    assert!(!claimant(&mut lp), "no signal: G names nothing of X");
    signal(&mut lp, 1, inbox, x, s, g);
    assert!(claimant(&mut lp), "G a claimant of X's sync ID by the signal alone");
}
