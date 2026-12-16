//! Entering a granted thing over real connections (spec/sync-set.md §2):
//! the grantee holds the thing by a strong, syncs its unit and reads it.

use crate::harness::{World, contacts, grant, fixture_with};
use osis_base::{Ak, Role, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::Mutation;
use osis_engine::sync::{Holding, Unit};
use osis_schema::core_types as ct;

fn ak() -> Ak {
    Ak::new("x:v.0").unwrap()
}

/// A thing node `i` mints with its account as admin, which holds it, with value `v`.
fn make(w: &mut World, i: usize, v: &str) -> Tid {
    make_as(w, i, v, false)
}

/// `make`, minted an actor: things may be minted with it as admin.
fn make_actor(w: &mut World, i: usize, v: &str) -> Tid {
    make_as(w, i, v, true)
}

fn make_as(w: &mut World, i: usize, v: &str, actor: bool) -> Tid {
    let v = v.to_owned();
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let t = if actor { e.new_actor_in(&mut m, d) } else { e.new_thing(&mut m, d) };
        m.set(t, &ak(), &Value::Str(v)).unwrap();
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    })
}

/// Node 0 makes T and grants node 1's account read on it; run. Built once per process
/// (`fixture_with`).
fn granted() -> (World, Tid) {
    fixture_with("grants granted", || {
        let mut w = contacts();
        let t = make(&mut w, 0, "hi");
        let bob = w.node(1).account.unwrap();
        w.told(0, t, bob, &grant(Role::Read)).unwrap();
        w.run();
        (w, t)
    })
}

// spec/sync-set.md §2: Alice grants Bob read on T and tells him; Bob holds T by a strong
// in his account, syncs T's unit over real connections and reads T.
#[test]
fn a_granted_thing_held_by_a_strong_syncs() {
    let (mut w, t) = granted();
    root_strong(&mut w, 1, t, true);
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T");
    assert!(w.engine(1).closure_holds(&t));
    let s = Unit::thing(t);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Read), "T's own unit");
}

// notes/test-harnesses.md: after Bob holds Alice's grant, `unit_tids_of`
// shows each node syncing T's unit; `describe_commit` names Alice's next write on T and its
// author, her node thing; `members_of` shows each node holding T's unit open to the other, and
// `view` Alice's roster, that write, her syncing and her open member of T; the settle round
// counters count that write's steps.
#[test]
fn debug_dumps_name_units_commits_and_rounds() {
    let (mut w, t) = granted();
    root_strong(&mut w, 1, t, true);
    let s = crate::harness::trace::short(&Unit::thing(t));
    let d = w.unit_tids_of(&t);
    let lines: Vec<&str> = d.lines().collect();
    assert!(lines[0].starts_with(&format!("n0: syncs [{s} ")), "{d}");
    assert!(lines[1].starts_with(&format!("n1: syncs [{s} ")), "{d}");
    osis_base::costs::take();
    let c = w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("again".into())).unwrap();
        e.commit(m).unwrap().unwrap()
    });
    w.run();
    let costs: std::collections::BTreeMap<&str, u64> = osis_base::costs::take().into_iter().map(|(n, _, k)| (n, k)).collect();
    let (steps, rounds, most) = (costs["settle steps"], costs["settle rounds"], costs["settle rounds most"]);
    assert!(steps > 0 && rounds >= steps && most <= crate::harness::ROUND_CAP && costs["settle follows moved"] <= rounds, "{costs:?}");
    #[cfg(debug_assertions)]
    {
        let d = w.describe_commit(&c);
        assert!(d.contains("Content by ") && d.contains("by ") && d.contains(" (n0) (node thing)") && d.contains(&format!("{t} x:v.0")), "{d}");
        let m = w.members_of(&t);
        for (i, j) in [(0, 1), (1, 0)] {
            assert!(m.lines().any(|l| l.starts_with(&format!("n{i} ")) && l.contains(&format!(" n{j} {s}: Member {{"))), "n{i} holds T's unit open to n{j}: {m}");
        }
        let v = w.view(0, &t);
        assert!(v.contains(&format!("    {d}")) && v.contains("  roster (") && v.contains(&format!(" n1 {s}: Member")) && v.contains(&format!("  n0: syncs [{s} ")), "{v}");
    }
    let _ = c;
}

// spec/sync-set.md §1, §2: a node paired to an account enters the account's profile, though the
// secrets its account's boxes give read the profile as derived from the account until the
// profile's keyset arrives: it holds the profile and syncs its unit, across a restart.
#[test]
fn a_paired_node_enters_the_profile() {
    let mut w = crate::harness::siblings();
    let p = w.node(1).profile.unwrap();
    let s = Unit::thing(p);
    for restart in [false, true] {
        if restart {
            w.power_off(2);
            w.power_on(2);
            w.run();
        }
        assert!(w.engine(2).closure_holds(&p), "the paired node holds the profile (restart {restart})");
        assert_eq!(w.engine(2).sync_holder(&s).unwrap(), Some(Holding::Read), "and syncs its unit (restart {restart})");
    }
}

// spec/links.md §5 Redeeming a locator, spec/sync-store.md §5: a locator's redemption is durable, and the store is
// the truth after a crash. Alice grants Bob read on T and tells him; while Bob's node redeems the
// locator it loses power at one of its next durable writes (its strong among them) and restarts
// in place. It redeems on from what its store holds and reads T, whichever write the crash took.
#[test]
fn a_crash_while_redeeming_still_enters_the_thing() {
    let (mut base, t) = {
        let mut w = contacts();
        let t = make(&mut w, 0, "hi");
        give_bob(&mut w, t, Role::Read);
        w.run();
        let bob = w.node(1).account.unwrap();
        w.tell(0, t, bob);
        assert!(w.node(1).node.redeeming(&t) && !w.engine(1).closure_holds(&t), "redeeming");
        (w, t)
    };
    for n in 0..8 {
        let mut w = base.copy();
        w.disk_fault(1, n, crate::harness::DiskFault::Crash);
        w.run();
        assert_eq!(w.closes, 1, "crashed at write {n}");
        assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T (crash at write {n})");
    }
}

/// Node 0 makes T and gives node 1's account `role` on it; node 1 holds it by a strong; run.
fn held(role: Role) -> (World, Tid) {
    let mut w = contacts();
    let t = make(&mut w, 0, "hi");
    let bob = w.node(1).account.unwrap();
    w.told(0, t, bob, &ct::Grant { role, until: None, may_grant: false, retain: false, floor: None }).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    (w, t)
}

/// Node `i` adds (`on`) or removes its account's strong to `t`; run.
fn root_strong(w: &mut World, i: usize, t: Tid, on: bool) {
    let d = w.node(i).account.unwrap();
    w.write(i, |e| {
        let mut m = Mutation::new();
        let v = Value::Strong(t);
        m.op(d, &ct::HOLDS, PathOp { path: vec![], op: if on { Op::Add(v) } else { Op::Remove(v) } }).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
}

// spec/permissions.md §2, spec/sync-set.md §2: a re-granted reader reads again; the node enters
// at its role as the role commits it holds show. Alice removes Bob from T (or lowers
// him to sync), then grants him read again and tells him; Bob, his strong kept, reads her next
// write: the role commits he holds give read again.
#[test]
fn a_reader_granted_again_reads_again() {
    for lowered in [false, true] {
        let (mut w, t) = held(Role::Read);
        w.expect_lost(1);
        let bob = w.node(1).account.unwrap();
        let new = lowered.then_some(grant(Role::Sync));
        w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { actor: bob.into(), new, retain: None })).unwrap();
        w.run();
        w.told(0, t, bob, &grant(Role::Read)).unwrap();
        w.run();
        w.write(0, |e| {
            let mut m = Mutation::new();
            m.set(t, &ak(), &Value::Str("again".into())).unwrap();
            e.commit(m).unwrap();
        });
        w.run();
        assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("again".into())), "lowered {lowered}: Bob reads again");
    }
}

/// Node 0 makes T and grants node 1's account read on it, telling it or not; run.
fn granted_told(tell: bool) -> (World, Tid) {
    let mut w = contacts();
    let t = make(&mut w, 0, "hi");
    let bob = w.node(1).account.unwrap();
    w.write(0, |e| e.grant(&t, &bob, &grant(Role::Read))).unwrap();
    if tell {
        w.tell(0, t, bob);
    }
    w.run();
    (w, t)
}

// spec/permissions.md §2.5, interim (notes/representation.md Build order): was First entry: a grant nobody is told of is valid and
// gives its holder's nodes nothing: Bob, holding T by a strong, reads nothing of it; told (a
// locator), he enters T at Alice's node and reads it.
#[test]
fn an_untold_grant_holds_nothing() {
    for tell in [false, true] {
        let (mut w, t) = granted_told(tell);
        root_strong(&mut w, 1, t, true);
        let read = w.engine(1).get(&t, &ak()).unwrap();
        assert_eq!(read.is_some(), tell, "told {tell}: Bob reads T");
        assert_eq!(w.engine(1).role_on(&t).unwrap().is_some(), tell, "told {tell}: Bob holds T's grant");
    }
}

// spec/sync-store.md §3 (Claims; Taking a claim), §6 Head, spec/sync-opens.md §4 (One open rule):
// grant and claim are one write, and a claim key among the head claim keys opens S whole. Alice grants Bob read and
// tells him while Bob's node reaches only Carol's node, which keeps T in a blind store; Alice's node goes
// off. Bob asks Carol's node Head, opens T's unit there by his claim key, finds his claim in the
// grant's blob and reads T: no reader of T online.
#[test]
fn a_grantee_gets_in_at_a_store_with_no_reader_online() {
    let mut w = crate::harness::history::world_of(0, 3, 3);
    let t = make(&mut w, 0, "hi");
    let (carol, bob) = (w.node(1).account.unwrap(), w.node(2).account.unwrap());
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    root_strong(&mut w, 2, t, true);
    let s = Unit::kept(t);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    // the grant reaches Carol's store; Alice's node goes off as soon as Bob's holds the locator
    let claims = w.store(1).head_claim_keys(&s).unwrap().len();
    w.told(0, t, bob, &grant(Role::Read)).unwrap();
    while w.engine(2).sync_holder(&s).unwrap().is_none() || w.store(1).head_claim_keys(&s).unwrap().len() == claims {
        assert!(w.step_or_wake(), "the locator reaches Bob");
    }
    w.power_off(0);
    assert_eq!(w.engine(2).get(&t, &ak()).unwrap(), None, "Bob reads nothing of T yet");
    w.run();
    assert_eq!(w.engine(2).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T, got in at Carol's store");
}

// spec/sync-store.md §3 (Taking a claim), notes/sync-driver.md (Failures: only a local fault
// fails a step): Carol's node keeps T in a blind store and takes a rotation's role entry as it
// comes on the stream. Each blob of the rotation refused as it is taken (planted, as a
// refusal of a peer's bytes: `Faults::open_fault`) is that entry's alone: her node stays open.
#[test]
fn a_refused_role_entry_at_a_blind_store_leaves_the_node_open() {
    let mut w = crate::harness::history::world_of(0, 2, 2);
    let t = make(&mut w, 0, "hi");
    let carol = w.node(1).account.unwrap();
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    let s = Unit::kept(t);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    let c = w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync, Role::Read, Role::Write, Role::Admin], &[])).unwrap().expect("a rotation");
    w.engine(1).core.faults.open_fault = w.engine(0).commit_blobs(&c).unwrap().iter().copied().collect();
    assert!(!w.engine(1).core.faults.open_fault.is_empty(), "the rotation's blobs");
    while w.step_or_wake() {}
    assert_eq!(w.closes, 0, "no step failed");
    assert!(!w.engine(1).closed(), "Carol's node open");
    assert!(w.store(1).entries(&s).unwrap().iter().any(|e| w.engine(1).core.faults.open_fault.contains(&e.blob)), "the refused entry came");
}

// spec/wire.md §5 (Claim pages), spec/sync-store.md §3 (Claim block; Bound; Taking a claim),
// spec/sync-opens.md §4: a rotation boxing more holders than one claim page holds goes with its
// claims in pages, and the store holding them lets every holder in. Alice's node writes pages of
// 2 claims; T has Carol's node keeping it in a blind store, and Bob and Dave granted read but not told, so
// the rotation's claims, one or more per holder padded to a power of two, go as 2 pages or more. Told after the rotation, with
// Alice's node off, Bob's and Dave's nodes, holding nothing of T, each get in at Carol's store by
// a claim only a page holds, take its entry from a page and read the write after the rotation.
// Carol's node takes the new sync secret by its sync claim in a page.
#[test]
#[ignore = "by hand: passes; 12 CPU-s alone, over a default test's limit (notes/time-limits.md)"]
fn a_rotation_boxing_more_holders_than_a_page_lets_each_in_at_a_store() {
    let mut w = crate::harness::history::world_of(0, 4, 4);
    let t = make(&mut w, 0, "before");
    let [carol, bob, dave] = [1, 2, 3].map(|i| w.node(i).account.unwrap());
    w.told(0, t, carol, &grant(Role::Sync)).unwrap();
    w.run();
    for i in 1..4 {
        root_strong(&mut w, i, t, true);
    }
    let s = Unit::kept(t);
    assert_eq!(w.engine(1).sync_holder(&s).unwrap(), Some(Holding::Kept), "Carol's node keeps T in a blind store");
    // from here every entry of Bob and Dave is in a page: a grant's 2 pad to 4
    w.write(0, |e| e.set_claim_page(2));
    for h in [bob, dave] {
        w.write(0, |e| e.grant(&t, &h, &grant(Role::Read))).unwrap();
    }
    w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync, Role::Read, Role::Write, Role::Admin], &[])).unwrap().expect("a rotation");
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("after".into())).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    // the rotation's entries went in pages to Carol's store
    let paged = w.store(1).entries(&s).unwrap().into_iter().map(|e| w.store(1).pages_of(&s, &e.blob).unwrap().len()).max();
    assert!(paged.is_some_and(|n| n >= 2), "the rotation's claims of three holders in pages of 2: {paged:?}");
    assert!(w.store(1).head_claim_keys(&s).unwrap().len() >= 3, "the store shows the claims in the pages at the head");
    let head = w.store(1).head(&s).unwrap().expect("a head");
    assert!(w.engine(1).kept_sync_secrets(&s).unwrap().iter().any(|(_, x)| head.bears(osis_crypto::RoleKey::Sync, &osis_crypto::role_key(osis_crypto::RoleKey::Sync, x).verifying_key())), "Carol's node took the head's sync secret from a page");
    for (i, h) in [(2, bob), (3, dave)] {
        assert_eq!(w.engine(i).sync_holder(&s).unwrap(), None, "node {i} holds nothing of T yet");
        w.tell(0, t, h);
    }
    while [2, 3].iter().any(|i| w.engine(*i).sync_holder(&s).unwrap().is_none()) {
        assert!(w.step_or_wake(), "the locators reach Bob and Dave");
    }
    w.power_off(0);
    w.run();
    for i in [2, 3] {
        assert_eq!(w.engine(i).get(&t, &ak()).unwrap(), Some(Value::Str("after".into())), "node {i} got in at Carol's store");
    }
}

// spec/sync-store.md §3 (Claims), spec/sync-opens.md §4-§5 (shows:
// its head claim keys; tests: its claim keys at the source's step): one unit with n and 10n holders
// (each granted apart, then a rotation boxing them all), what a node keeping it in a blind store shows for
// it (each head claim key is a filter entry) and what one new grantee getting in at that store costs
// (claim keys indexed, claim blocks verified, beacons, decapsulations), counted: each grows at most
// linearly with the holders, and the grantee's own work not at all.
#[test]
#[ignore = "by hand: passes; 18 CPU-s alone, over a default test's limit (notes/time-limits.md)"]
fn an_open_at_a_store_costs_at_most_linear_in_holders() {
    let measure = |n: usize| {
        let mut w = crate::harness::history::world_of(0, 3, 3);
        let t = make(&mut w, 0, "hi");
        let (carol, bob) = (w.node(1).account.unwrap(), w.node(2).account.unwrap());
        w.told(0, t, carol, &grant(Role::Sync)).unwrap();
        w.run();
        root_strong(&mut w, 1, t, true);
        root_strong(&mut w, 2, t, true);
        let s = Unit::kept(t);
        for _ in 0..n {
            w.write(0, |e| {
                let mut m = Mutation::new();
                let me = e.tid();
                let x = e.new_thing(&mut m, me);
                e.commit(m).unwrap();
                e.set_actor(&x, true).unwrap();
                e.grant(&t, &x, &grant(Role::Read)).unwrap();
            });
        }
        w.run();
        w.write(0, |e| e.rotate_leaving_out(&t, &[Role::Sync, Role::Read, Role::Write, Role::Admin], &[])).unwrap().expect("a rotation");
        w.run();
        let shown = w.store(1).head_claim_keys(&s).unwrap().len();
        // one new grantee, getting in at the store alone (as `a_grantee_gets_in_at_a_store_*`)
        let beacons = w.node(2).node.opens().work().beacons;
        osis_base::costs::take();
        let claims = w.store(1).head_claim_keys(&s).unwrap().len();
        w.told(0, t, bob, &grant(Role::Read)).unwrap();
        while w.engine(2).sync_holder(&s).unwrap().is_none() || w.store(1).head_claim_keys(&s).unwrap().len() == claims {
            assert!(w.step_or_wake(), "the locator reaches Bob");
        }
        w.power_off(0);
        w.run();
        assert_eq!(w.engine(2).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob reads T, got in at Carol's store");
        let costs: std::collections::BTreeMap<&str, u64> = osis_base::costs::take().into_iter().map(|(k, _, c)| (k, c)).collect();
        let at = |name: &str| costs.get(name).copied().unwrap_or(0);
        let open = [
            ("claims indexed at the store", (w.store(1).head_claim_keys(&s).unwrap().len() - claims) as u64),
            ("blocks verified at the store", at("store: claim blocks verified @node 1")),
            ("blocks verified at the grantee", at("store: claim blocks verified @node 2")),
            ("beacons at the grantee", w.node(2).node.opens().work().beacons - beacons),
            ("decapsulations at the grantee", at("kem: decapsulate @node 2")),
        ];
        (shown as u64, open)
    };
    let (small, large) = (measure(2), measure(20));
    eprintln!("holders 2 then 20: filter entries for S {} / {}", small.0, large.0);
    for ((name, a), (_, b)) in small.1.iter().zip(large.1.iter()) {
        eprintln!("  {name}: {a} / {b}");
    }
    assert!(large.0 <= 10 * small.0 + 8, "filter entries for S: {} at n, {} at 10n", small.0, large.0);
    for ((name, a), (_, b)) in small.1.iter().zip(large.1.iter()) {
        assert!(*b <= 10 * a + 8, "{name}: {a} at n, {b} at 10n");
    }
}

// spec/commits.md §4 (Unjudgeable: a part waits for each listed thing's record and those up its
// chain), spec/validity.md §3 Evidence of a commit: node 2 joins T by node 0's write link and
// writes on it, signed by its node thing along node, account, K. Node 1, a told grantee holding T
// and connected only to node 0, learns node 2's account from the record blob node 0 logs beside
// the write, and reads the write.
#[test]
fn a_link_joiners_write_reaches_another_reader() {
    let mut w = contacts();
    w.add_node();
    let t = make(&mut w, 0, "hi");
    let bob = w.node(1).account.unwrap();
    w.told(0, t, bob, &grant(Role::Write)).unwrap();
    w.run();
    root_strong(&mut w, 1, t, true);
    let link = w.make_link(0, t, Role::Write);
    w.redeem(2, &link);
    w.run();
    assert_eq!(w.redeem(2, &link), osis_sync::types::Waiting::Done, "node 2 joined");
    w.write(2, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str("from 2".into())).unwrap();
        e.commit(m).unwrap();
    });
    w.run();
    for i in [0, 1] {
        assert_eq!(w.engine(i).get(&t, &ak()).unwrap(), Some(Value::Str("from 2".into())), "node {i} reads node 2's write");
    }
}

/// Node 0 removes node 1's account from `t`.
fn remove_bob(w: &mut World, t: Tid) {
    let bob = w.node(1).account.unwrap();
    w.write(0, |e| e.lower(&t, &osis_engine::flows::grants::Lowering { actor: bob.into(), new: None, retain: None })).unwrap();
}

/// Node 0 grants node 1's account `role` on `t`, telling nobody.
fn give_bob(w: &mut World, t: Tid, role: Role) {
    let bob = w.node(1).account.unwrap();
    w.write(0, |e| e.grant(&t, &bob, &grant(role))).unwrap();
}

/// Run, then node 0 tells node 1 of `t` (its locator, which writes the strong once it reaches
/// `t`); run.
fn tell_bob(w: &mut World, t: Tid) {
    w.run();
    let bob = w.node(1).account.unwrap();
    w.tell(0, t, bob);
    w.run();
}

/// What node 1 holds of `t`'s unit.
fn bobs_holding(w: &mut World, t: Tid) -> Option<Holding> {
    let s = t;
    [Unit::kept(s), Unit::thing(s)].iter().find_map(|u| w.engine(1).sync_holder(u).unwrap())
}

// spec/sync-store.md §2 (Unit), spec/keys.md §15 (Lost access): Alice grants Bob read on
// T, removes him and grants him sync, and tells him; Bob holds T by a strong. His sync secret
// comes by the grant's claim alone, which no step his `keys.0` (of his reading) records bears: he
// keeps T in a blind store, and never drops the claim's secret for lost access.
#[test]
fn a_reader_removed_then_granted_sync_keeps_it_in_a_blind_store() {
    let (mut w, t) = granted();
    w.expect_lost(1);
    osis_base::costs::take();
    remove_bob(&mut w, t);
    give_bob(&mut w, t, Role::Sync);
    tell_bob(&mut w, t);
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
    let dropped = osis_base::costs::take().into_iter().filter(|(k, _, _)| *k == "lost access: sync secrets alone dropped").count();
    assert_eq!(dropped, 0, "a node holding sync secrets alone dropped them for lost access");
}

// spec/keys.md §15 (Lost access: a sync secret whose epoch covers every departure of its own
// things stays, a claim's, after a grant it cannot read): in one go, Alice grants Bob sync on T, removes him,
// grants him read, removes him and grants him sync again; Bob holds T by a strong and is told. Losing
// read he keeps the newest sync epoch, the last grant's claim's: he keeps T in a blind store at its head.
#[test]
fn a_removed_reader_given_sync_again_keeps_the_epoch_its_claim_gave() {
    let mut w = contacts();
    w.expect_lost(1);
    let t = make(&mut w, 0, "hi");
    for role in [Some(Role::Sync), None, Some(Role::Read), None, Some(Role::Sync)] {
        match role {
            Some(r) => give_bob(&mut w, t, r),
            None => remove_bob(&mut w, t),
        }
    }
    root_strong(&mut w, 1, t, true);
    tell_bob(&mut w, t);
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
    let s = Unit::kept(t);
    let head = w.store(0).head(&s).unwrap().expect("a head");
    assert!(w.engine(1).kept_sync_secrets(&s).unwrap().iter().any(|(_, x)| head.bears(osis_crypto::RoleKey::Sync, &osis_crypto::role_key(osis_crypto::RoleKey::Sync, x).verifying_key())), "Bob holds the head's sync secret");
}

// spec/sync-store.md §3 (Taking a claim: a sync holder, the sync secret): Bob, granted sync on T, removed, granted read, removed
// and granted sync again, holding T by a strong and told, holds pending role commits of T whose history boxes the last grant's
// claim opens. The transaction taking that claim's secret opens them too: every transaction of
// Bob's equals a fresh load of his store (`Engine::check_every_tx`), not only an input's end.
#[test]
fn a_claims_sync_secret_opens_the_boxes_it_unlocks_in_its_own_transaction() {
    let mut w = contacts();
    w.expect_lost(1);
    w.engine(1).check_every_tx(true);
    let t = make(&mut w, 0, "hi");
    for role in [Some(Role::Sync), None, Some(Role::Read), None, Some(Role::Sync)] {
        match role {
            Some(r) => give_bob(&mut w, t, r),
            None => remove_bob(&mut w, t),
        }
    }
    root_strong(&mut w, 1, t, true);
    tell_bob(&mut w, t);
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
}

// spec/sync-judgement.md §2 (Logging certificates: a record a role entry's evidence names goes as a
// record), interim (notes/representation.md Build order), was (Holding a stub: role entries alone): Bob makes T1 in T0 and grants
// Alice read on T1 (its epochs random then); T1 holds T0 by a strong and the public reads T0, so T1's
// readers open its minting from T0. Alice, holding T1 as a stub until her grant applies, shown its
// role entries alone, judges them by the record blob carrying T1's record, and reads T1.
#[test]
fn a_grantee_judges_a_thing_minted_in_another_by_its_record_blob() {
    let mut w = contacts();
    let t0 = make_actor(&mut w, 1, "t0");
    let t1 = w.write(1, |e| {
        let mut m = Mutation::new();
        let t = e.new_thing(&mut m, t0);
        m.set(t, &ak(), &Value::Str("t1".into())).unwrap();
        m.op(t0, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap();
        e.commit(m).unwrap();
        t
    });
    let alice = w.node(0).account.unwrap();
    w.told(1, t1, alice, &grant(Role::Read)).unwrap();
    w.write(0, |e| {
        let mut m = Mutation::new();
        m.op(alice, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t1)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.write(1, |e| {
        let mut m = Mutation::new();
        m.op(t1, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t0)) }).unwrap();
        e.commit(m).unwrap();
    });
    w.write(1, |e| e.grant(&t0, &Tid::PUBLIC, &grant(Role::Read))).unwrap();
    w.run();
    assert_eq!(w.engine(0).get(&t1, &ak()).unwrap(), Some(Value::Str("t1".into())), "Alice reads T1 by her grant");
}

// spec/links.md §5 (Redeeming: a locator reaches its target once the node holds a role on it
// by its grants as held): Alice grants Bob sync on T and tells him. His redemption takes the claim's
// sync secret, then reaches T by his sync grant: it writes his strong, and he keeps T in a blind store.
#[test]
fn a_told_sync_grantee_keeps_the_thing_in_a_blind_store() {
    let mut w = contacts();
    let t = make(&mut w, 0, "hi");
    give_bob(&mut w, t, Role::Sync);
    tell_bob(&mut w, t);
    let bob = w.node(1).account.unwrap();
    assert!(w.engine(1).get_typed(&bob, &ct::HOLDS).unwrap().unwrap_or_default().contains(&osis_base::Ref::Strong(osis_base::Strong(t))), "the redemption wrote the strong");
    assert_eq!(bobs_holding(&mut w, t), Some(Holding::Kept), "Bob keeps T in a blind store");
}

/// Bob's account (nodes 1 and 3) reads Alice's T; Carol (node 2) keeps T in a blind store and is the
/// only node Alice (node 0) meets. Alice took Bob's and Carol's keys shown by hand, so nothing
/// she reads carries Bob's keys but T. Built once per process: the world, T, Bob, node 3.
fn reader_account() -> (World, (Tid, Tid, usize)) {
    fixture_with("grants reader account", || {
        let mut w = World::new(0);
        for _ in 0..3 {
            w.add_node();
        }
        let n3 = w.pair(1);
        w.run();
        let (bob, carol) = (w.node(1).account.unwrap(), w.node(2).account.unwrap());
        let t = make(&mut w, 0, "hi");
        for (i, h, role) in [(1, bob, Role::Read), (2, carol, Role::Sync)] {
            let keys = w.engine(i).holder_keys(&h).unwrap();
            w.write(0, |e| e.grant_shown(&t, &h, &keys, &grant(role))).unwrap();
        }
        w.run();
        w.tell(0, t, bob);
        w.tell(0, t, carol);
        for i in [1, 2] {
            root_strong(&mut w, i, t, true);
        }
        w.discover(1, 2);
        w.discover(2, 1);
        w.run();
        assert_eq!(w.engine(n3).get(&t, &ak()).unwrap(), Some(Value::Str("hi".into())), "Bob's second node reads T");
        w.partition(0, 1);
        w.partition(0, n3);
        (w, (t, bob, n3))
    })
}

fn set(w: &mut World, i: usize, t: Tid, v: &str) {
    w.write(i, |e| {
        let mut m = Mutation::new();
        m.set(t, &ak(), &Value::Str(v.into())).unwrap();
        e.commit(m).unwrap();
    });
}

fn newest_read(w: &mut World, i: usize, t: &Tid) -> osis_crypto::Epoch {
    w.engine(i).epochs(t).unwrap().read.newest().unwrap()
}

// spec/keys.md §13 (Required rotation: a removal and its rotation are one role commit),
// spec/keys.md §12 (Reported): Bob's node 1 removes node 3 from Bob's account. The removal
// is Bob's new keyset, which node 1 logs under T; Alice, meeting only Carol's store, takes it
// with the removal, rotates T before she writes and boxes Bob at the new keyset: Bob reads
// what she writes, node 3 holds none of T's epochs since, and Bob is never stranded.
#[test]
fn a_removal_from_a_reader_reaches_the_writer_with_its_new_keyset() {
    let (mut w, (t, bob, n3)) = reader_account();
    let before = newest_read(&mut w, 0, &t);
    let node3 = w.engine(n3).tid();
    let removal = *w.write(1, |e| e.remove_node(&bob, &node3, false, &[])).unwrap().commits.first().unwrap();
    for i in [0, 1, 2] {
        w.partition(i, n3);
    }
    w.run();
    assert!(w.engine(0).header(&removal).is_some(), "Alice holds the removal, Bob's new keyset");
    set(&mut w, 0, t, "after");
    w.run();
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("after".into())), "Bob reads what came after");
    let newest = newest_read(&mut w, 0, &t);
    assert_ne!(newest, before, "Alice rotated T");
    assert!(w.engine(n3).epochs(&t).is_none_or(|e| e.read.secret(&newest).is_none()), "node 3 opens nothing new");
    let s = Unit::thing(t);
    assert!(w.engine(1).stranded(&s).unwrap().is_none(), "Bob is not stranded");
}

// spec/keys.md §13 (the departure stays uncovered until the next node that may rotate does
// so: a self-removal carries none), spec/keys.md §12 (Holders: a departure from
// M reaches A only as M's new keyset): node 3 leaves Bob's account itself, meeting only node 1.
// Node 1 rotates Bob's account and logs the keyset under T; Alice takes it and re-keys T: Bob
// reads what she writes, under an epoch node 3 never held, and is never stranded.
#[test]
fn a_self_removal_from_a_reader_reaches_the_writer_as_its_new_keyset() {
    let (mut w, (t, bob, n3)) = reader_account();
    w.expect_lost(3);
    let before = newest_read(&mut w, 0, &t);
    w.partition(2, n3);
    let node3 = w.engine(n3).tid();
    w.write(n3, |e| e.lower(&bob, &osis_engine::flows::Lowering { actor: node3.into(), new: None, retain: None })).unwrap();
    w.run();
    w.partition(1, n3);
    w.run();
    set(&mut w, 0, t, "after");
    w.run();
    assert_eq!(w.engine(1).get(&t, &ak()).unwrap(), Some(Value::Str("after".into())), "Bob reads what came after");
    let newest = newest_read(&mut w, 0, &t);
    assert_ne!(newest, before, "Alice rotated T");
    assert!(w.engine(n3).epochs(&t).is_none_or(|e| e.read.secret(&newest).is_none()), "node 3 opens nothing new");
    let s = Unit::thing(t);
    assert!(w.engine(1).stranded(&s).unwrap().is_none(), "Bob is not stranded");
}

// spec/sync-status.md §4 (Stranded), spec/keys.md §14 (Re-seal): writer Bob rotates T's read
// boxing Alice and himself, and Carol a junk box (her box from the epoch before, which looks
// like any other and opens nothing), twice. Each time Carol, stranded, tells Alice, whose asked
// re-seal writes over the junk box, and Carol reads again (failed: a report went once per sync
// key and holder keys, which a read rotation moves neither of, so Carol never asked again).
#[test]
fn a_reader_junk_boxed_twice_asks_twice() {
    let mut w = World::new(0);
    w.expect_stranded(2);
    for _ in 0..3 {
        w.add_node();
    }
    crate::harness::history::introduce(&mut w);
    w.run();
    let t = make(&mut w, 0, "hi");
    let [alice, bob, carol] = [0, 1, 2].map(|i| w.node(i).account.unwrap());
    w.told(0, t, bob, &grant(Role::Write)).unwrap();
    w.told(0, t, carol, &grant(Role::Read)).unwrap();
    w.run();
    for i in [1, 2] {
        root_strong(&mut w, i, t, true);
    }
    let s = Unit::thing(t);
    assert!(w.engine(2).stranded(&s).unwrap().is_none(), "Carol reads T");
    for round in 0..2 {
        let before = newest_read(&mut w, 1, &t);
        w.write(1, |e| e.rotate_boxing_junk(&t, &[Role::Read], &[alice, bob], &[carol])).unwrap();
        w.run();
        assert_ne!(newest_read(&mut w, 0, &t), before, "round {round}: Alice holds Bob's epoch");
        assert!(w.engine(2).stranded(&s).unwrap().is_none(), "round {round}: Carol stays stranded");
    }
}
