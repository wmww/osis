//! The public in sync (spec/sync-set.md §2 T's keys open; spec/sync-opens.md §4-§5; spec/wire.md
//! §10 locators): what the public reads
//! is carried whole by every unit whose strongs reach it, entered by readers served only that
//! unit, and opened by anyone holding a locator.

use crate::harness::history::{self, Gives, value_ak};
use crate::harness::{World, grant, two_nodes};
use osis_base::{Role, Tid, Value};
use osis_engine::Mutation;
use osis_schema::core_types as ct;

/// Node `i` makes a thing minted with `admin`, holding `v`, held by a strong from `admin`.
fn make(w: &mut World, i: usize, admin: Tid, v: &str) -> Tid {
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = m.create(e.thing_record(admin, None));
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        strong(&mut m, admin, t);
        e.commit(m).unwrap();
        t
    })
}

fn strong(m: &mut Mutation, from: Tid, to: Tid) {
    m.op(from, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(Value::Strong(to)) }).unwrap();
}

fn set(w: &mut World, i: usize, t: Tid, v: &str) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap();
    });
}

fn reads(w: &mut World, i: usize, t: &Tid) -> Option<Value> {
    w.engine(i).get(t, &value_ak()).ok().flatten()
}

/// T (node 0's, kept unread by node 1, read by node 2) strongs P, a thing node 0 made public, and
/// D, a dependent of X, another public thing T reaches no other way. Node 2 reaches node 1 alone,
/// which keeps T unread: whatever node 2 reads of P and D it reads from T's sync ID.
fn reaching_public() -> (World, Tid, Tid, Tid) {
    let (mut w, t, _) = history::three(Gives::Reads, 1);
    let a = w.node(0).account.unwrap();
    let p = make(&mut w, 0, a, "p1");
    let x = make(&mut w, 0, a, "x1");
    let d = make(&mut w, 0, x, "d1");
    for g in [p, x] {
        w.write(0, |e| e.grant(&g, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    }
    w.write(0, |e| {
        let mut m = Mutation::new();
        strong(&mut m, t, p);
        strong(&mut m, t, d);
        e.commit(m).unwrap();
    });
    w.partition(0, 2);
    w.run();
    (w, t, p, d)
}

// spec/permissions.md §1 (The public): the public's removal is carried while a strong reaches the
// thing, and the public's departure rotates read as any. Node 0 removes the public from P and
// writes again while cut off from node 2, whose one source is node 1's store of T. P's removal is
// P's own role entry, under P's sync ID, which node 1 does not keep: until it reaches node 2,
// node 2's view still carries P in T's unit (spec/sync-set.md §3 A thing leaving a sync unit: each
// holder by its own view), and it reads nothing written since. Once node 0 is back the removal
// reaches node 2 and P leaves T's unit there as at node 0 (model control `WhileRead`: without the
// removal it would keep P in the unit).
#[test]
fn removing_the_public_ends_what_a_reader_of_the_referrer_reads_spec_sync_set_2() {
    let (mut w, t, p, _) = reaching_public();
    w.write(0, |e| e.lower(&p, &osis_engine::flows::Lowering { holder: Tid::PUBLIC, new: None, retain: None })).unwrap();
    set(&mut w, 0, p, "p2");
    w.run();
    assert!(!w.engine(0).sync_unit(&t).contains(&p), "P left T's unit at its logger");
    assert_ne!(reads(&mut w, 2, &p), Some(Value::Str("p2".into())), "nothing written since the removal");
    w.heal();
    w.run();
    assert!(!w.engine(2).sync_unit(&t).contains(&p), "and at the reader, once the removal reaches it");
    assert_ne!(reads(&mut w, 2, &p), Some(Value::Str("p2".into())), "nothing written since the removal");
}

// spec/sync-inbox.md §6 (First contact): node 1
// redeems a locator of P while node 0 is unreachable and restarts: the redeem goes on from its
// kept row (as a share link's), and once node 0 is back node 1 reads P.
#[test]
fn a_public_redeem_goes_on_across_a_restart_spec_sync_inbox_6() {
    let mut w = two_nodes();
    let a = w.node(0).account.unwrap();
    let p = make(&mut w, 0, a, "p1");
    w.write(0, |e| e.grant(&p, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.partition(0, 1);
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.advance(1_000);
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(w.node(1).node.redeeming(&p), "kept across the restart");
    w.heal();
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p1".into())), "read by the locator");
    assert!(!w.node(1).node.redeeming(&p), "redeemed");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(!w.node(1).node.redeeming(&p), "nothing kept once redeemed");
}

// spec/wire.md §10, spec/sync-set.md §4, spec/sync-opens.md §4-§5: redeeming a locator writes
// a strong to its target. Node 1, holding no role of node 0's and nothing of P, redeems a locator
// of P and reads it.
#[test]
fn a_stranger_opens_a_public_thing_by_a_locator_spec_wire_10() {
    let mut w = two_nodes();
    let a = w.node(0).account.unwrap();
    let p = make(&mut w, 0, a, "p1");
    w.write(0, |e| e.grant(&p, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is public");
    assert_eq!(reads(&mut w, 1, &p), None, "a stranger to P");
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p1".into())), "read by the locator");
    assert!(!w.node(1).node.redeeming(&p), "redeemed: the strong holds it");
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Done);
}


// spec/sync-set.md §2 (Dependent entry), §4 (Redeeming a locator), spec/wire.md §10:
// node 0 makes X public, X strongs D (X's dependent); node 1, a stranger, redeems a locator of
// D. Its account's strong to D enters X's unit, read by the public's grant, so node 1 reads D and
// keeps receiving D's writes under X's sync ID (no node reading its account holds D otherwise);
// once the public is removed it reads nothing written since.
#[test]
fn a_stranger_redeems_a_locator_to_a_dependent_and_follows_it_spec_sync_set_2() {
    let mut w = two_nodes();
    let a = w.node(0).account.unwrap();
    let x = make(&mut w, 0, a, "x1");
    let d = make(&mut w, 0, x, "d1");
    w.write(0, |e| e.grant(&x, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let link = w.locator(0, d).expect("D is public");
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.run();
    assert_eq!(reads(&mut w, 1, &d), Some(Value::Str("d1".into())), "read by the locator");
    assert!(!w.node(1).node.redeeming(&d), "redeemed: the strong holds it");
    set(&mut w, 0, d, "d2");
    w.run();
    assert_eq!(reads(&mut w, 1, &d), Some(Value::Str("d2".into())), "D's later writes reach it");
    w.write(0, |e| e.lower(&x, &osis_engine::flows::Lowering { holder: Tid::PUBLIC, new: None, retain: None })).unwrap();
    set(&mut w, 0, d, "d3");
    w.run();
    assert_ne!(reads(&mut w, 1, &d), Some(Value::Str("d3".into())), "nothing written since the removal");
}

// spec/sync-opens.md §5 (Opening), spec/crypto.md §4 (Roles secrets): X rotates after the public's
// grant, so the grant's commit is wrapped under an epoch older than the current one. A stranger redeeming a locator of X opens it by the roles secrets the history of the
// box's epoch carries, holding no role yet, and reads X.
#[test]
fn a_stranger_redeems_a_locator_after_a_rotation_spec_crypto_4() {
    let mut w = two_nodes();
    let a = w.node(0).account.unwrap();
    let p = make(&mut w, 0, a, "p1");
    w.write(0, |e| e.grant(&p, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    let q = make(&mut w, 0, a, "q");
    w.write(0, |e| e.grant(&p, &q, &grant(Role::Read))).unwrap();
    w.write(0, |e| e.lower(&p, &osis_engine::flows::Lowering { holder: q, new: None, retain: None })).unwrap();
    w.run();
    let link = w.locator(0, p).expect("P is public");
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p1".into())), "read by the locator");
}

// spec/wire.md §10, spec/sync-set.md §4: the link text is untrusted. A crafted locator of D,
// a dependent of X that the public does not read, names Y (another thing the public reads) as
// D's independent with Y's sync ID: node 1 follows Y and opens it, but D's record says its
// independent is X, whose public grant is never held, so it writes no strong to D (the link
// reaches nothing: spec/sync-set.md §4) and reads nothing of it.
#[test]
fn a_locator_naming_another_independent_reads_nothing_of_its_target_spec_wire_10() {
    let mut w = two_nodes();
    let a = w.node(0).account.unwrap();
    let x = make(&mut w, 0, a, "x1");
    let d = make(&mut w, 0, x, "d1");
    let y = make(&mut w, 0, a, "y1");
    w.write(0, |e| e.grant(&y, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    let Some(osis_blob::Link::Locator(ly)) = w.locator(0, y) else { panic!("Y is public") };
    let crafted = osis_blob::Link::Locator(osis_blob::Locator { target: d, independent: Some(y), ..ly });
    assert_eq!(w.redeem_any(1, &crafted), osis_sync::types::Waiting::Pending);
    w.run();
    assert_eq!(reads(&mut w, 1, &d), None, "D read by a link naming another independent");
    assert_eq!(reads(&mut w, 1, &x), None);
    let b = w.node(1).account.unwrap();
    let held: std::collections::BTreeSet<osis_base::Ref> = w.engine(1).get_typed(&b, &ct::HOLDS).unwrap().unwrap_or_default();
    assert!(!held.contains(&osis_base::Ref::Strong(osis_base::Strong(d))), "a strong to D written");
}

/// Node 0 grants node 1's account `role` on `t`, telling it (`Engine::signal_grant`).
fn give(w: &mut World, t: Tid, role: Role) {
    let b = w.node(1).account.unwrap();
    w.write(0, |e| e.grant(&t, &b, &grant(role)).and_then(|_| e.signal_grant(&t, &b, &[]))).unwrap();
}

/// Node 0 removes `holder` from `t`.
fn remove(w: &mut World, t: Tid, holder: Tid) {
    w.write(0, |e| e.lower(&t, &osis_engine::flows::Lowering { holder, new: None, retain: None })).unwrap();
}

/// Node 1's account strongs `t` from `holds.0`.
fn hold(w: &mut World, t: Tid) {
    let b = w.node(1).account.unwrap();
    w.write(1, |e| {
        let mut m = Mutation::new();
        strong(&mut m, b, t);
        e.commit(m).unwrap();
    });
}

/// How node 1 holds `t`'s sync ID (`None`: not in its sync set).
fn holding(w: &mut World, t: &Tid) -> Option<osis_engine::sync::Holding> {
    let s = w.engine(0).sync_id_of(t).unwrap().expect("a sync ID");
    w.engine(1).sync_set().unwrap().ids.get(&s).map(|h| h.1)
}

// spec/sync-ids.md §3 (Claim block: a rotation carries its holders' claims, the public's among
// them, bound to its new sync epoch; Taking a claim: the public's, in the blocks bound to the head):
// X is public, then holds read on Y, which rotates X's sync (its holder keys: a step past the
// public's grant). Node 1's account holds sync on X and strongs it: node 1 reads X by the
// public's claim at the new head.
#[test]
fn a_node_keeping_a_thing_unread_reads_it_by_the_publics_claim_past_a_rotation_spec_sync_ids_3() {
    let mut w = crate::harness::contacts();
    let a = w.node(0).account.unwrap();
    let x = make(&mut w, 0, a, "x");
    let y = make(&mut w, 0, a, "y");
    w.write(0, |e| e.grant(&x, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.write(0, |e| e.grant(&y, &x, &grant(Role::Read))).unwrap();
    give(&mut w, x, Role::Sync);
    hold(&mut w, x);
    w.run();
    assert_eq!(holding(&mut w, &x), Some(osis_engine::sync::Holding::Read), "X read by the public's grant");
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x".into())));
}

/// Node 1's account reads X and holds sync on Y, which it strongs; X holds read on Y. Returns X, Y.
/// Nothing tells node 1 of X's grant (spec/sync-set.md §2 Own things: a grant to a holder on the
/// way that the node holds no copy of counts for nothing): it keeps Y unread, as
/// `stubs::a_read_chain_no_reader_can_name_reads_nothing_spec_sync_set_2` also checks.
fn y_through_x(w: &mut World) -> (Tid, Tid) {
    let a = w.node(0).account.unwrap();
    let x = make(w, 0, a, "x");
    let y = make(w, 0, a, "y1");
    w.write(0, |e| e.grant(&y, &x, &grant(Role::Read))).unwrap();
    give(w, x, Role::Read);
    give(w, y, Role::Sync);
    for t in [x, y] {
        hold(w, t);
    }
    w.run();
    assert_eq!(holding(w, &y), Some(osis_engine::sync::Holding::Unread), "control: Y kept unread while untold");
    assert_eq!(reads(w, 1, &y), None, "control: Y read through an untold grant");
    (x, y)
}

// spec/sync-set.md §2 (T's keys open; Own things): `y_through_x`, then X's unit references Y. Node 1,
// reading X, holds Y through X's unit, X's grant on Y with it, and reads Y.
#[test]
fn a_grant_to_a_holder_a_node_is_told_of_by_a_reference_reads_through_it_spec_sync_set_2() {
    let mut w = crate::harness::contacts();
    let (x, y) = y_through_x(&mut w);
    w.write(0, |e| {
        let mut m = Mutation::new();
        strong(&mut m, x, y);
        e.commit(m).unwrap();
    });
    w.run();
    set(&mut w, 0, y, "y2");
    w.run();
    assert_eq!(holding(&mut w, &y), Some(osis_engine::sync::Holding::Read), "Y read through X");
    assert_eq!(reads(&mut w, 1, &y), Some(Value::Str("y2".into())));
}

// spec/sync-set.md §2 (T's keys open; Stubs; Own things): `y_through_x`, then X's unit weaks Y,
// so carries Y's stub. Node 1, reading X, holds Y's role entries by that cut, X's grant among them,
// and reads Y.
#[test]
fn a_grant_to_a_holder_a_node_is_told_of_by_a_stub_reads_through_it_spec_sync_set_2() {
    let mut w = crate::harness::contacts();
    let (x, y) = y_through_x(&mut w);
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.op(x, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(Value::Weak(y)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    set(&mut w, 0, y, "y2");
    w.run();
    assert_eq!(holding(&mut w, &y), Some(osis_engine::sync::Holding::Read), "Y read through X");
    assert_eq!(reads(&mut w, 1, &y), Some(Value::Str("y2".into())));
}

// spec/sync-set.md §2 (Own things; First entry), spec/sync-inbox.md §5 (Grant signal: its fire's
// weak brings Y's stub to the inbox's unit): `y_through_x`, then node 0 tells X of its grant by a
// signal to X's inbox, which X's unit carries. Node 1, reading X, holds Y's role entries by that
// stub and reads Y.
#[test]
fn a_grant_to_a_holder_a_node_is_told_of_by_a_signal_reads_through_it_spec_sync_set_2() {
    let mut w = crate::harness::contacts();
    let (x, y) = y_through_x(&mut w);
    let i = make(&mut w, 0, x, "i");
    w.write(0, |e| -> osis_engine::Result<()> {
        let mut setting: ct::RetentionSetting = e.get_typed(&i, &ct::RETENTION)?.unwrap_or_default();
        setting.take_inbox_signals();
        let mut m = Mutation::new();
        m.set(i, &ct::RETENTION, &setting)?;
        e.commit(m)?;
        e.set_inbox(x, i)
    })
    .unwrap();
    w.run();
    w.write(0, |e| e.signal_grant(&y, &x, &[])).unwrap();
    w.run();
    set(&mut w, 0, y, "y2");
    w.run();
    assert_eq!(holding(&mut w, &y), Some(osis_engine::sync::Holding::Read), "Y read through X");
    assert_eq!(reads(&mut w, 1, &y), Some(Value::Str("y2".into())));
}

// spec/permissions.md §3 (Lost access: a node keeps what its roles give), §1 (The public): node
// 1 redeems a locator of P and holds Q, public too, by its account's read. The public is removed
// from both, P's removal written while node 1's redemption of it is in flight: node 1 reads P no
// more, Q still.
#[test]
fn the_publics_removal_ends_what_it_alone_gave_spec_permissions_3() {
    let mut w = crate::harness::contacts();
    let a = w.node(0).account.unwrap();
    let [p, q] = ["p", "q"].map(|v| make(&mut w, 0, a, v));
    for t in [p, q] {
        w.write(0, |e| e.grant(&t, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    }
    give(&mut w, q, Role::Read);
    hold(&mut w, q);
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.redeem_any(1, &link);
    for t in [p, q] {
        remove(&mut w, t, Tid::PUBLIC);
    }
    w.run();
    assert_eq!(reads(&mut w, 1, &p), None, "P read after the public's removal");
    assert_eq!(reads(&mut w, 1, &q), Some(Value::Str("q".into())), "Q read by the account's grant");
}

// spec/permissions.md §3 (Lost access), §1: U, read by node 1's account, strongs P, which the
// public reads. The public's read is removed and granted again: node 1 reads P again by the new
// grant's epoch, and what is written since.
#[test]
fn the_public_granted_again_is_read_again_spec_permissions_3() {
    let mut w = crate::harness::contacts();
    let a = w.node(0).account.unwrap();
    let [u, p] = ["u", "p"].map(|v| make(&mut w, 0, a, v));
    w.write(0, |e| {
        let mut m = Mutation::new();
        strong(&mut m, u, p);
        e.commit(m).unwrap();
    });
    give(&mut w, u, Role::Read);
    hold(&mut w, u);
    w.write(0, |e| e.grant(&p, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p".into())), "control: P read by the public");
    remove(&mut w, p, Tid::PUBLIC);
    w.run();
    assert_eq!(reads(&mut w, 1, &p), None, "control: P lost with the public");
    set(&mut w, 0, p, "p2");
    w.write(0, |e| e.grant(&p, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    assert_eq!(reads(&mut w, 1, &p), Some(Value::Str("p2".into())), "P read again, its write since");
}

// spec/sync-ids.md §3 (Taking a claim: the public's claim held without reading S, in the blocks
// bound to its head alone), spec/sync-opens.md §4 (Admissible): node 0 makes X public and removes
// the public, then grants node 1's account sync, which node 1 strongs: it keeps X unread and takes
// nothing from the public's claim at the older step. Node 0 grants the public read again: node 1
// takes the public's claim at X's head and reads X.
#[test]
fn a_node_keeping_a_thing_unread_takes_the_publics_claim_at_its_head_spec_sync_ids_3() {
    let mut w = crate::harness::contacts();
    let a = w.node(0).account.unwrap();
    let x = make(&mut w, 0, a, "x");
    w.write(0, |e| e.grant(&x, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    remove(&mut w, x, Tid::PUBLIC);
    give(&mut w, x, Role::Sync);
    hold(&mut w, x);
    w.run();
    assert_eq!(holding(&mut w, &x), Some(osis_engine::sync::Holding::Unread), "X kept unread");
    assert_eq!(reads(&mut w, 1, &x), None, "X read by an older step's public claim");
    w.write(0, |e| e.grant(&x, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x".into())), "X read by the public's claim at its head");
}

