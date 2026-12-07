//! Stubs in sync (spec/sync-set.md §2 Stubs): a
//! unit carries the stubs of what it references but does not carry whole and of the holders on its
//! chains, logged under its unit by a node holding their role entries; a node reading the unit
//! holds each stub and follows its role entries from the thing's own units. Node 0 makes every
//! thing here; node 1, of another account holding no grant of its own, reaches them only by
//! redeeming a locator of U, the referrer, so whatever it holds of the rest it found by U.

use crate::harness::history::value_ak;
use crate::harness::{World, grant};
use osis_base::{Ak, Role, Tid, Value};
use osis_engine::Mutation;
use osis_engine::sync::Holding;
use osis_schema::core_types as ct;

/// Node 0 makes a thing minted with its account, holding `v`, held by a strong from the account.
fn make(w: &mut World, v: &str) -> Tid {
    let a = w.node(0).account.expect("an account");
    make_in(w, a, v)
}

/// `make`, minted an actor: things may be minted with it as admin.
fn make_actor(w: &mut World, v: &str) -> Tid {
    let a = w.node(0).account.expect("an account");
    make_as(w, a, v, true)
}

/// Node 0 makes a thing minted with `admin`, holding `v`, held by a strong from `admin`.
fn make_in(w: &mut World, admin: Tid, v: &str) -> Tid {
    make_as(w, admin, v, false)
}

fn make_as(w: &mut World, admin: Tid, v: &str, actor: bool) -> Tid {
    w.write(0, |e| {
        let mut m = Mutation::new();
        let rec = e.thing_record(admin, None);
        let t = if actor { m.create_actor(rec) } else { m.create(rec) };
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        m.op(admin, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    })
}

/// Node 1 holds `t` by a strong from its account.
fn hold(w: &mut World, t: Tid) {
    let b = w.node(1).account.expect("an account");
    w.write(1, |e| {
        let mut m = Mutation::new();
        m.op(b, &ct::HOLDS, osis_crdt::PathOp { path: Vec::new(), op: osis_crdt::Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
    });
}

/// Node 0 grants `to` `r` on `t` and tells it (`told`).
fn tell(w: &mut World, t: Tid, to: Tid, r: Role) {
    w.told(0, t, to, &grant(r)).unwrap();
}

fn set(w: &mut World, t: Tid, v: &str) {
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap();
    });
}

/// Node 0 sets `from`'s reference aspect to `r` (a strong or a weak).
fn refer(w: &mut World, from: Tid, r: Value) {
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(from, &Ak::new("x:ref.0").unwrap(), &r).unwrap();
        e.commit(m).unwrap();
    });
}

fn set_role(w: &mut World, on: Tid, to: Tid, role: Option<Role>) {
    match role {
        Some(r) => drop(w.write(0, |e| if to.is_public() { Ok(Default::default()) } else { e.set_actor(&to, true) }.and_then(|_| e.grant(&on, &to, &grant(r)))).unwrap()),
        None => drop(w.write(0, |e| e.lower(&on, &osis_engine::flows::Lowering { holder: to, new: None, retain: None })).unwrap()),
    }
}

fn reads(w: &mut World, i: usize, t: &Tid) -> Option<Value> {
    w.engine(i).get(t, &value_ak()).ok().flatten()
}

/// How node `i` holds `t`'s unit as node 0 knows it (`None`: not in its sync set).
fn holding(w: &mut World, i: usize, t: &Tid) -> Option<Holding> {
    w.engine(0).unit_head(t).unwrap().expect("a unit");
    let ids = &w.engine(i).sync_set().unwrap().ids;
    [osis_engine::sync::Unit::kept(*t), osis_engine::sync::Unit::thing(*t)].iter().find_map(|u| ids.get(u)).copied()
}

/// U, made public, set up by `arrange`; node 1 redeems a locator of U and runs.
fn redeemed(arrange: impl FnOnce(&mut World, Tid)) -> (World, Tid) {
    let mut w = crate::harness::contacts();
    let u = make(&mut w, "u");
    set_role(&mut w, u, Tid::PUBLIC, Some(Role::Read));
    arrange(&mut w, u);
    w.run();
    let link = w.locator(0, u).expect("U is public");
    w.redeem_any(1, &link);
    w.run();
    assert!(reads(&mut w, 1, &u).is_some(), "node 1 reads U by the locator");
    (w, u)
}

// spec/sync-set.md §2 (T's keys open: the public's grant read from X's role parts, which U's
// unit carries): U strongs X, which node 0 made public: node 1, reading U, reads X.
#[test]
fn a_public_thing_referenced_is_read_by_the_referrers_reader() {
    let mut x = Tid::PUBLIC;
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        set_role(w, x, Tid::PUBLIC, Some(Role::Read));
        refer(w, u, Value::Strong(x));
    });
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x".into())));
}

// spec/sync-opens.md §4 (Admissible: every thing whose keysets the node holds is tested),
// spec/sync-set.md §2 (A hop's removal): U strongs X; X grants R read; R grants U read, and
// node 1's account B read, told (node 1 holds R). Node 1 finds X by U and holds none of X's
// roster, which alone names R: it tries R's claim key there, and reads X (fails with claimants
// only the holders the role parts held name). R then removes B and U, and node 0 writes X
// again: node 1 reads nothing written since.
#[test]
fn a_holder_named_only_by_the_roster_not_held_opens_it() {
    let (mut x, mut r) = (Tid::PUBLIC, Tid::PUBLIC);
    let (mut w, u) = redeemed(|w, u| {
        x = make(w, "x1");
        r = make(w, "r");
        set_role(w, x, r, Some(Role::Read));
        set_role(w, r, u, Some(Role::Read));
        refer(w, u, Value::Strong(x));
    });
    let b = w.node(1).account.expect("an account");
    tell(&mut w, r, b, Role::Read);
    hold(&mut w, r);
    w.run();
    assert_eq!(reads(&mut w, 1, &r), Some(Value::Str("r".into())), "node 1 reads R, told");
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x1".into())), "node 1 reads X through R");
    set_role(&mut w, r, b, None);
    set_role(&mut w, r, u, None);
    set(&mut w, x, "x2");
    w.run();
    assert_ne!(reads(&mut w, 1, &x), Some(Value::Str("x2".into())), "nothing of X written since");
}

// spec/sync-set.md §2 (Stubs: without a sync secret of X, a role given later through a holder is
// found by that holder's claim): U strongs X and grants it sync, so node 1, reading U, follows X
// as a stub, holding no secret of X. Node 1 then reads R, told, and X grants R read: node 1 reads X.
#[test]
fn a_role_given_later_through_a_held_holder_opens_a_stub() {
    let (mut x, mut r) = (Tid::PUBLIC, Tid::PUBLIC);
    let (mut w, _) = redeemed(|w, u| {
        x = make_actor(w, "x");
        r = make(w, "r");
        set_role(w, u, x, Some(Role::Sync));
        refer(w, u, Value::Strong(x));
    });
    assert_eq!(holding(&mut w, 1, &x), Some(Holding::Stub), "X a stub");
    let b = w.node(1).account.expect("an account");
    tell(&mut w, r, b, Role::Read);
    hold(&mut w, r);
    w.run();
    assert_eq!(reads(&mut w, 1, &r), Some(Value::Str("r".into())), "node 1 reads R, told");
    assert_eq!(holding(&mut w, 1, &x), Some(Holding::Stub), "X still a stub");
    set_role(&mut w, x, r, Some(Role::Read));
    w.run();
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x".into())), "node 1 reads X through R");
}

// spec/sync-set.md §2 (Stubs: a role given later through a holder is found by that holder's
// claim), spec/sync.md §1 (Sharing point: a stub reached by a strong with no secret of it is
// followed as one) (randomized differential): U strongs X and grants it sync, so X's record reaches node 1 with U
// and node 1 holds no secret of X. X grants R1 read; R1 reaches node 1's account B directly (told)
// or through R2 (each hop told and held). In any order of those writes and of node 1 redeeming U,
// node 1 ends reading X; where X grants a decoy D instead, never (failed while such a stub was
// not followed as a sharing point: nothing tested a claim at X's head).
#[test]
fn a_stubs_role_through_held_holders_is_found_in_any_order() {
    #[derive(Clone, Copy, Debug)]
    enum Step {
        Enter,
        GrantX,
        Hop,
        ToldLast,
        TellFirst,
        HoldFirst,
        HoldLast,
    }
    for seed in 0..6u64 {
        let mut z = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = || {
            z ^= z << 13;
            z ^= z >> 7;
            z ^= z << 17;
            z
        };
        let (two, decoy) = (seed % 2 == 1, seed % 3 == 2);
        let mut w = crate::harness::contacts();
        let b = w.node(1).account.expect("an account");
        let u = make(&mut w, "u");
        set_role(&mut w, u, Tid::PUBLIC, Some(Role::Read));
        let x = make_actor(&mut w, "x");
        set_role(&mut w, u, x, Some(Role::Sync));
        refer(&mut w, u, Value::Strong(x));
        let r1 = make(&mut w, "r1");
        let last = if two { make(&mut w, "r2") } else { r1 };
        let d = make(&mut w, "d");
        let mut steps = vec![Step::Enter, Step::GrantX, Step::ToldLast, Step::HoldLast];
        if two {
            steps.extend([Step::Hop, Step::TellFirst, Step::HoldFirst]);
        }
        for i in (1..steps.len()).rev() {
            steps.swap(i, (next() % (i as u64 + 1)) as usize);
        }
        for step in &steps {
            match step {
                Step::Enter => {
                    let link = w.locator(0, u).expect("U is public");
                    w.redeem_any(1, &link);
                }
                Step::GrantX => set_role(&mut w, x, if decoy { d } else { r1 }, Some(Role::Read)),
                Step::Hop => set_role(&mut w, r1, last, Some(Role::Read)),
                Step::ToldLast => tell(&mut w, last, b, Role::Read),
                Step::TellFirst => w.tell(0, r1, b),
                Step::HoldFirst => hold(&mut w, r1),
                Step::HoldLast => hold(&mut w, last),
            }
            w.run();
        }
        let why = format!("seed {seed}: two holders {two}, decoy {decoy}, steps {steps:?}");
        assert_eq!(reads(&mut w, 1, &last), Some(Value::Str(if two { "r2" } else { "r1" }.into())), "{why}: node 1 reads the last holder");
        assert_eq!(reads(&mut w, 1, &x), (!decoy).then(|| Value::Str("x".into())), "{why}: node 1 reads X through its holders alone");
    }
}

// spec/sync-opens.md §5 (Testing: holding no secret, a change of the things whose claims it tests
// asks Head again): U strongs X and grants it sync; X grants R1
// read, so node 1, reading U, holds R1's record with X's role entries. Node 1 is told of R1 and
// holds it as a stub with no role there, so node 0 refuses it Head of R1. R1 then grants R2 read
// and R2 grants node 1's account B read, told, which moves nothing of R1's head at node 0: node 1,
// holding R2's keysets now, asks Head of R1 again and reads it by R2's claim.
#[test]
fn a_holder_refused_head_asks_again_once_it_holds_new_keys() {
    let (mut x, mut r1, mut r2) = (Tid::PUBLIC, Tid::PUBLIC, Tid::PUBLIC);
    let (mut w, _) = redeemed(|w, u| {
        x = make_actor(w, "x");
        r1 = make(w, "r1");
        r2 = make(w, "r2");
        set_role(w, u, x, Some(Role::Sync));
        refer(w, u, Value::Strong(x));
        set_role(w, x, r1, Some(Role::Read));
    });
    let b = w.node(1).account.expect("an account");
    w.tell(0, r1, b);
    hold(&mut w, r1);
    w.run();
    assert_eq!(holding(&mut w, 1, &r1), Some(Holding::Stub), "R1 a stub");
    set_role(&mut w, r1, r2, Some(Role::Read));
    tell(&mut w, r2, b, Role::Read);
    hold(&mut w, r2);
    w.run();
    assert_eq!(reads(&mut w, 1, &r1), Some(Value::Str("r1".into())), "node 1 reads R1 through R2");
}

// spec/sync-opens.md §4 (Admissible): U strongs X; X grants R1 read, R1 grants R2 read,
// R2 grants U and node 1's account B read. Node 1 is told of R2 and of R1 (it redeems each's
// locator and holds both): it reads R1 by R2's claim key and X by R1's, neither roster held
// before.
#[test]
fn a_chain_each_hop_told_is_read_through_its_far_holders() {
    let (mut x, mut r1, mut r2) = (Tid::PUBLIC, Tid::PUBLIC, Tid::PUBLIC);
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        r1 = make(w, "r1");
        r2 = make(w, "r2");
        set_role(w, x, r1, Some(Role::Read));
        set_role(w, r1, r2, Some(Role::Read));
        set_role(w, r2, u, Some(Role::Read));
        refer(w, u, Value::Strong(x));
    });
    let b = w.node(1).account.expect("an account");
    tell(&mut w, r2, b, Role::Read);
    w.tell(0, r1, b);
    hold(&mut w, r2);
    hold(&mut w, r1);
    w.run();
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x".into())), "node 1 reads X through R1 and R2");
}

// spec/sync-set.md §2 (Stubs: a holder at sync or above on the roster of a thing it holds):
// U strongs X, which grants U read and H sync; H grants U read. Node 1 reads X directly and
// follows H as a stub, holding none of H's content, though U's keys open H.
#[test]
fn a_roster_holder_is_followed_as_a_stub_alone() {
    let (mut x, mut h) = (Tid::PUBLIC, Tid::PUBLIC);
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        h = make(w, "h");
        set_role(w, x, u, Some(Role::Read));
        set_role(w, x, h, Some(Role::Sync));
        set_role(w, h, u, Some(Role::Read));
        refer(w, u, Value::Strong(x));
    });
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x".into())), "node 1 reads X");
    assert_eq!(holding(&mut w, 1, &h), Some(Holding::Stub), "H a stub");
    assert_eq!(reads(&mut w, 1, &h), None, "none of H's content");
}

// spec/sync-opens.md §4 (Covers: for a thing unit in the stub class, an open covering a thing
// covers each holder at sync or above there): U strongs X, which grants U read and H sync; H grants
// G read, H's role entry alone. No open node 1 holds covers H (U holds nothing on H), yet node 1,
// following H as a stub, holds the blob of H's grant to G and its wait on all ends (fails with H's
// stub covered only as H's content is).
#[test]
fn a_holder_stub_is_served_within_the_open_of_what_it_holds() {
    let (mut x, mut h) = (Tid::PUBLIC, Tid::PUBLIC);
    let mut gc = osis_engine::flows::Done::default();
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        h = make(w, "h");
        set_role(w, x, u, Some(Role::Read));
        set_role(w, x, h, Some(Role::Sync));
        refer(w, u, Value::Strong(x));
        let g = make(w, "g");
        w.write(0, |e| e.set_actor(&g, true)).unwrap();
        gc = w.write(0, |e| e.grant(&h, &g, &grant(Role::Read))).unwrap();
    });
    assert_eq!(holding(&mut w, 1, &h), Some(Holding::Stub), "H a stub");
    let blobs = w.engine(0).commit_blobs(&gc.commits[0]).unwrap();
    assert!(!blobs.is_empty() && blobs.iter().all(|b| w.node(1).store.blob_len(b).unwrap().is_some()), "node 1 holds H's grant to G");
    assert_eq!(w.wait(1, osis_sync::types::Scope::All), osis_sync::types::Waiting::Done, "node 1's wait on all ends");
}

// spec/sync-set.md §2 (Stubs: a weak brings no stub and nothing else): U weaks X, which grants U
// read. Node 1, reading U, holds nothing of X (fails with a weak bringing X's stub).
#[test]
fn a_weak_brings_nothing() {
    let mut x = Tid::PUBLIC;
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        set_role(w, x, u, Some(Role::Read));
        refer(w, u, Value::Weak(x));
    });
    assert_eq!(holding(&mut w, 1, &x), None, "nothing of X");
}

// spec/sync-set.md §2 (Stubs: a reference to a thing the unit's keys do not open where the unit
// holds sync; Node closure: kept unread): U strongs X, which grants U sync. Node 1 keeps X unread
// (it stores X's unit) and reads none of it.
#[test]
fn a_reference_at_sync_keeps_the_thing_unread() {
    let mut x = Tid::PUBLIC;
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        set_role(w, x, u, Some(Role::Sync));
        refer(w, u, Value::Strong(x));
    });
    assert_eq!(holding(&mut w, 1, &x), Some(Holding::Unread), "X kept unread");
    assert_eq!(reads(&mut w, 1, &x), None);
}

// spec/sync-set.md §2 (the node's role: the public's among its own things'; Node closure: kept
// unread): U strongs X, which grants the public sync. Node 1, reading U and holding nothing else
// of X, keeps X unread.
#[test]
fn a_strong_where_the_public_syncs_keeps_the_thing_unread() {
    let mut x = Tid::PUBLIC;
    let (mut w, _) = redeemed(|w, u| {
        x = make(w, "x");
        set_role(w, x, Tid::PUBLIC, Some(Role::Sync));
        refer(w, u, Value::Strong(x));
    });
    assert_eq!(holding(&mut w, 1, &x), Some(Holding::Unread), "X kept unread");
    assert_eq!(reads(&mut w, 1, &x), None);
}

// spec/sync-set.md §2 (Node closure; Not held): node 0 grants node 1's account read on X and
// tells it nothing; node 1 strongs X from its node root. Nothing it syncs carries X and it holds
// no signal: it holds nothing of X, and X's unit is not in its sync set (control:
// `a_public_thing_referenced_is_read_by_the_referrers_reader_*`, the reference carried by U).
#[test]
fn an_unsignalled_grant_holds_nothing() {
    let mut x = Tid::PUBLIC;
    let (mut w, _) = redeemed(|w, _| x = make(w, "x"));
    let b = w.node(1).account.expect("an account");
    set_role(&mut w, x, b, Some(Role::Read));
    w.write(1, |e| e.hold(osis_base::Strong(x))).unwrap();
    w.run();
    assert_eq!(reads(&mut w, 1, &x), None, "nothing of X");
    assert_eq!(holding(&mut w, 1, &x), None, "X's unit not synced");
}

// spec/sync-opens.md §4 (Admissible: every thing whose keysets the node holds is tested): node 0
// grants node 1's account A sync on T1 and on T0 and tells it; node 1 holds both; T0 grants T1
// sync, untold, and removes A. Node 1 holds no roster of T0 naming T1, but holds T1's sync
// keyset: it tries T1's claim key at T0's head and keeps T0 unread through T1.
#[test]
fn a_sync_chain_untold_is_kept_by_the_holders_claim() {
    let mut w = crate::harness::contacts();
    let a = w.node(1).account.expect("an account");
    let (t1, t0) = (make(&mut w, "t1"), make(&mut w, "t0"));
    for t in [t1, t0] {
        set_role(&mut w, t, a, Some(Role::Sync));
        hold(&mut w, t);
        w.tell(0, t, a);
    }
    set_role(&mut w, t0, t1, Some(Role::Sync));
    set_role(&mut w, t0, a, None);
    w.run();
    assert_eq!(holding(&mut w, 1, &t1), Some(Holding::Unread), "T1 kept unread");
    assert_eq!(holding(&mut w, 1, &t0), Some(Holding::Unread), "T0 kept unread through T1");
    assert_eq!(reads(&mut w, 1, &t0), None, "nothing of T0 read");
}

// spec/sync-set.md §2 (Stub: every holder holds the thing's role entries), spec/sync-set.md §2
// (Own things): node 0 tells node 1's account A of read on T1, strongs T1 from T0, then tells A of
// sync on T0, which node 1 holds, and grants T1 read on T0, untold. Node 1, keeping T0 by its sync,
// holds T0's role entries, so T1's grant counts there: it reads T0 through T1.
#[test]
fn a_store_reads_through_a_holder_its_role_entries_name() {
    let mut w = crate::harness::contacts();
    let a = w.node(1).account.expect("an account");
    let (t0, t1) = (make(&mut w, "t0"), make(&mut w, "t1"));
    tell(&mut w, t1, a, Role::Read);
    refer(&mut w, t0, Value::Strong(t1));
    tell(&mut w, t0, a, Role::Sync);
    set_role(&mut w, t0, t1, Some(Role::Read));
    hold(&mut w, t0);
    w.run();
    assert_eq!(holding(&mut w, 1, &t0), Some(Holding::Read), "T0 read");
    assert_eq!(reads(&mut w, 1, &t0), Some(Value::Str("t0".into())));
}

// spec/data-model.md §9 (every thing a core aspect's value names is named by a weak: a creation record's admin),
// spec/sync-set.md §2 (Stubs: a weak to a thing the unit holds sync or above on, the public's role
// by its grant counting as every party's): node 0 makes X, granting the public sync, and U minted
// with X as admin; it tells node 1's account read on U, which node 1 holds. U's record weaks X:
// node 1 holds X as a stub (fails with the public's sync counted for no stub: nothing of X held).
#[test]
fn a_record_weaks_its_mint_admin_where_the_public_holds_a_role() {
    let mut w = crate::harness::contacts();
    let a = w.node(1).account.expect("an account");
    let x = make_actor(&mut w, "x");
    set_role(&mut w, x, Tid::PUBLIC, Some(Role::Sync));
    let u = make_in(&mut w, x, "u");
    tell(&mut w, u, a, Role::Read);
    hold(&mut w, u);
    w.run();
    assert!(reads(&mut w, 1, &u).is_some(), "node 1 reads U");
    assert_eq!(holding(&mut w, 1, &x), Some(Holding::Stub), "X a stub");
}

// spec/crypto.md §4 (Who wraps under what: a certificate a node keeping the unit unread reads
// under a sync epoch's roles secret, any other under a read epoch's), spec/sync-set.md §2
// (Stub): U weaks X, which grants U read and Z write; node 1's account holds sync on U alone.
// Node 1 keeps U unread and opens U's roster, but not X's stub: it never learns X's roster.
// Fails where every certificate blob under U's unit is wrapped under the sync roles secret.
#[test]
fn a_sync_holder_opens_the_units_roster_but_no_stub() {
    let mut w = crate::harness::contacts();
    let u = make(&mut w, "u");
    let x = make(&mut w, "x");
    let z = make(&mut w, "z");
    set_role(&mut w, x, u, Some(Role::Read));
    set_role(&mut w, x, z, Some(Role::Write));
    refer(&mut w, u, Value::Weak(x));
    let b = w.node(1).account.expect("an account");
    tell(&mut w, u, b, Role::Sync);
    w.run();
    assert_eq!(holding(&mut w, 1, &u), Some(Holding::Unread), "node 1 keeps U unread");
    assert!(w.engine(0).roster(&x).contains_key(&z));
    assert!(w.engine(1).roster(&u).contains_key(&b), "node 1 opens U's roster");
    assert!(!w.engine(1).roster(&x).contains_key(&z), "node 1 opens nothing of X's roster");
}

// spec/crypto.md §4 (Who wraps under what: a certificate copy carrying any part a store reads
// goes under a sync epoch's roles secret), spec/sync-judgement.md §2 Public key record: U weaks X, which grants U
// read, and U grants X read, so X's key commit is in
// U's stub of X and in X's public key record, which a store of U reads.
// Node 1, holding sync on U alone, holds X's keys. Fails where a copy goes under a read epoch
// when the stub adds parts to what the store reads.
#[test]
fn a_sync_holder_opens_its_holders_key_records_a_stub_also_carries() {
    let mut w = crate::harness::contacts();
    let u = make(&mut w, "u");
    let x = make(&mut w, "x");
    set_role(&mut w, x, u, Some(Role::Read));
    set_role(&mut w, u, x, Some(Role::Read));
    refer(&mut w, u, Value::Weak(x));
    let b = w.node(1).account.expect("an account");
    tell(&mut w, u, b, Role::Sync);
    w.run();
    assert_eq!(holding(&mut w, 1, &u), Some(Holding::Unread), "node 1 keeps U unread");
    let keys = w.engine(0).current_keys(&x).unwrap();
    assert!(!keys.is_empty());
    assert_eq!(w.engine(1).current_keys(&x).unwrap(), keys, "node 1 holds X's key record");
}

// spec/sync-judgement.md §2 (Copies: no `secrets.0` part is in any excerpt): as above, X's key commit
// carries X's keys, which a store of U reads, and X's boxes. Node 1, holding sync on U alone,
// holds X's keys but no `secrets.0` part of X. Fails where an excerpt carries a `secrets.0` part.
#[test]
fn a_sync_holder_opens_no_box_of_a_holder_whose_keys_it_reads() {
    let mut w = crate::harness::contacts();
    let u = make(&mut w, "u");
    let x = make(&mut w, "x");
    set_role(&mut w, x, u, Some(Role::Read));
    set_role(&mut w, u, x, Some(Role::Read));
    refer(&mut w, u, Value::Weak(x));
    let b = w.node(1).account.expect("an account");
    tell(&mut w, u, b, Role::Sync);
    w.run();
    assert_eq!(holding(&mut w, 1, &u), Some(Holding::Unread), "node 1 keeps U unread");
    assert_eq!(w.engine(1).current_keys(&x).unwrap(), w.engine(0).current_keys(&x).unwrap(), "node 1 holds X's key record");
    let boxes = |e: &mut osis_engine::Engine| -> usize {
        let cs = e.commit_ids();
        cs.iter().map(|c| {
            let Some(bytes) = e.commit_bytes(c).unwrap() else { return 0 };
            let blob = osis_commit::CommitBlob::decode(&bytes).unwrap();
            blob.parts.iter().filter(|p| blob.header.aspects.get(p.ai).is_some_and(|a| a.tid == x && a.ak.as_str() == "secrets.0")).count()
        }).sum()
    };
    assert!(boxes(w.engine(0)) > 0, "node 0 holds X's boxes");
    assert_eq!(boxes(w.engine(1)), 0, "node 1 holds no box of X");
}

// spec/keys.md §15 (Lost access: a sync secret older than one that stays stays with it,
// its history box opening it again): as above, but R keeps a holder Z, so it stays a sharing point
// node 1 follows: node 1 settles once removed (fails with the older
// epochs forgotten: each reading of R's `secrets.0` gave them back, and the drop ran again).
#[test]
fn a_holder_removed_from_a_shared_holder_settles() {
    let (mut x, mut r) = (Tid::PUBLIC, Tid::PUBLIC);
    let (mut w, u) = redeemed(|w, u| {
        x = make(w, "x1");
        r = make(w, "r");
        let z = make(w, "z");
        set_role(w, x, r, Some(Role::Read));
        set_role(w, r, u, Some(Role::Read));
        set_role(w, r, z, Some(Role::Read));
        refer(w, u, Value::Strong(x));
    });
    let b = w.node(1).account.expect("an account");
    tell(&mut w, r, b, Role::Read);
    hold(&mut w, r);
    w.run();
    assert_eq!(reads(&mut w, 1, &x), Some(Value::Str("x1".into())), "node 1 reads X through R");
    set_role(&mut w, r, b, None);
    set_role(&mut w, r, u, None);
    set(&mut w, x, "x2");
    w.run();
    assert_ne!(reads(&mut w, 1, &x), Some(Value::Str("x2".into())), "nothing of X written since");
}
