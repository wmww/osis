//! Flows between nodes of different accounts end to end through the product's sync, nothing
//! carried by hand after the contact exchange (`introduce`).

use crate::harness::{World, grant};
use osis_base::{Role, Value};
use osis_engine::Mutation;
use osis_engine::sync::Unit;
use osis_engine::flows::Lowering;


// spec/permissions.md §3 (Re-seal: a node that may rotate re-seals a current holder without a box
// at a current epoch; Complete pass: it decides at the end of a complete pass of the actor's sync
// IDs): node 0 grants node 2 read while node 1, an admin cut off from it, removes node 3 (a
// rotation); once healed node 2 has no box at node 1's epoch, and an admin re-seals it at the end
// of the complete pass a role commit from elsewhere began (by the trigger or by node 2's stranded
// ask, either alone enough), so node 2 reads a write under it.
#[ignore = "step 3 (notes/dependence-proposal.md Build order): storm gone (heads per source); node 2 reads thing 0 unlike the reference, untraced"]
#[test]
fn a_raced_grant_is_resealed_at_a_complete_passs_end_spec_perm_3() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, check, world_of};
    let mut w = world_of(0, 4, 4);
    w.cap = crate::harness::STORM_CAP;
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 1, Gives::Writes), Grant(0, 0, 3, Gives::Reads), Run], String::new());
    let t = w.history.things[0].0;
    let a1 = w.node(1).account.unwrap();
    w.write(0, |e| e.grant(&t, &a1, &grant(Role::Admin))).unwrap();
    w.run();
    let _script = crate::harness::play(&mut w, &[Partition(0, 1), Partition(1, 2), Partition(1, 3), Grant(0, 0, 2, Gives::Reads), Run, Remove(1, 0, crate::harness::history::Holder::Node(3)), Run, Heal, Run, Write(0, 0), Run], String::new());
    check(&mut w);
}

// spec/sync-opens.md §4 (Admissible: tests the claim keys at the source's head), §5 (Testing: a
// claim key's Hit refused asks that peer Head): node 0 removes node 2 from t and writes. Node 2 asks
// both its sources Head; node 1, keeping t unread, answers its own older head, node 0 the new
// one. Each source's head counts for its own connection, so node 2's claim keys settle and it goes
// quiet (fails, a storm, with one heard head per unit that each answer replaces: its claim keys
// move at every answer, re-marking t on both connections).
#[test]
fn a_removed_reader_asking_two_sources_at_two_heads_goes_quiet_spec_sync_opens_4() {
    use crate::harness::history::{Gives, three};
    let (mut w, t, _) = three(Gives::Reads, 1);
    let a2 = w.node(2).account.unwrap();
    w.write(0, |e| {
        e.lower(&t, &Lowering { holder: a2, new: None, retain: None })?;
        let mut m = Mutation::new();
        m.set(t, &osis_base::Ak::new("u:w.0").unwrap(), &Value::Str("after".into())).unwrap();
        e.commit(m)
    })
    .unwrap();
    w.run();
    assert_eq!(w.engine(2).get(&t, &osis_base::Ak::new("u:w.0").unwrap()).ok().flatten(), None, "node 2 reads nothing written after its removal");
}

// spec/sync-judgement.md §3 (own store: what is logged together goes in `ts` order): node 0 writes
// an aspect of t, removes node 2's account from t, and writes other aspects of t (none covering
// another), all before its sync steps: one sync logs them all under S, in the order made. Enough writes that their commit IDs
// do not sort in that order (asserted), so logging in ID order fails this.
#[ignore = "step 3 (notes/dependence-proposal.md Build order): storm gone (heads per source); store node 1 never takes the removal: node 0's head lists no step key at its new sync epoch, so node 1 finds no claim there, and node 0 holds the kept unit no more"]
#[test]
fn a_removal_is_logged_before_what_was_written_after_it_spec_sync_judgement_3() {
    use crate::harness::history::{Gives, three};
    let (mut w, t, s) = three(Gives::Reads, 1);
    let s = Unit::kept(s);
    let a2 = w.node(2).account.unwrap();
    let made: Vec<osis_base::CommitId> = w.write(0, |e| {
        let write = |e: &mut osis_engine::Engine, i: usize| {
            let mut m = Mutation::new();
            m.set(t, &osis_base::Ak::new(format!("u:w{i}.0")).unwrap(), &Value::Str(format!("write {i}"))).unwrap();
            e.commit(m).unwrap().unwrap()
        };
        let mut made = vec![write(e, 0)];
        made.push(e.lower(&t, &Lowering { holder: a2, new: None, retain: None }).unwrap().commits[0]);
        for i in 1..6 {
            made.push(write(e, i));
        }
        made
    });
    let mut by_id = made.clone();
    by_id.sort();
    assert_ne!(by_id, made, "the commit IDs sort in the order made: this reaches nothing");
    w.run();
    let at = |w: &mut World, x: osis_base::CommitId| {
        let es = w.store(0).entries(&s).unwrap();
        let b = es.into_iter().find(|e| w.engine(0).blob_commit(&e.blob) == Some(x)).expect("an own entry under S").blob;
        w.store(0).first_logged(&s, &b).unwrap().expect("logged")
    };
    let logged: Vec<_> = made.iter().map(|c| at(&mut w, *c)).collect();
    assert!(logged.windows(2).all(|p| p[0] < p[1]), "logged in the order made: {logged:?}");
}

// spec/permissions.md §8, §1: a node paired to an account pairs another
// (pairing): the third node is on D's roster and joins (`paired`), reading the rotation that
// added the second.
#[test]
fn a_paired_node_pairs_another_spec_permissions_8() {
    let mut w = crate::harness::siblings();
    let n = w.pair(2);
    w.run();
    assert!(w.engine(n).node_root().is_some());
}

// spec/crypto.md §4 (State at a cut), §5 (Passing on: floors), notes/history-less-grant.md (What
// a newcomer gets): node 0 writes t twice, then grants node 1's account read without
// history (told by a locator); node 1 holds t. Through only sync it reads t's current value, holds no body carrying
// an earlier write of it, and reads what node 0 writes next.
#[test]
fn a_from_now_grantee_reads_the_current_state_and_no_earlier_write_spec_crypto_4() {
    use crate::harness::Step::*;
    use crate::harness::history::{value_ak, world_of};
    let mut w = world_of(0, 2, 2);
    let _ = crate::harness::play(&mut w, &[New(0), Write(0, 0), Run], String::new());
    let t = w.history.things[0].0;
    let before: Vec<(String, osis_base::CommitId)> = w.history.values.clone().into_iter().collect();
    assert_eq!(before.len(), 2, "two writes before the grant");
    let now = w.engine(0).get(&t, &value_ak()).unwrap().expect("a current value");
    let a1 = w.node(1).account.unwrap();
    w.write(0, |e| e.grant_with(&t, &a1, &grant(Role::Read), osis_engine::flows::grants::History::None)).unwrap();
    w.tell(0, t, a1);
    w.run();
    let _ = crate::harness::play(&mut w, &[Strong(1, None, 0), Run], String::new());
    assert_eq!(w.engine(1).get(&t, &value_ak()).unwrap(), Some(now), "the current state");
    for (v, c) in &before {
        let e = w.engine(1);
        let parts = e.body(c).unwrap().map(|b| b.parts).unwrap_or_default();
        let held = e.header(c).is_some_and(|h| parts.iter().any(|ai| h.aspects.get(*ai).is_some_and(|a| a.tid == t && a.ak == value_ak())));
        assert!(!held, "node 1 holds the write of {v:?} from before its grant");
    }
    let c = w.write(0, |e| {
        let mut m = Mutation::new();
        m.set(t, &value_ak(), &Value::Str("after".into())).unwrap();
        e.commit(m)
    });
    assert!(c.unwrap().is_some());
    w.run();
    assert_eq!(w.engine(1).get(&t, &value_ak()).unwrap(), Some(Value::Str("after".into())), "what follows the grant");
}

// spec/commits.md §5 (Fixed retention; Covered), spec/crypto.md §4 (Established: a `secrets.0`
// snapshot keys its epochs): node 0 grants and removes node 1 three times on t (each removal
// rotates), node 2 writing; past `ROLE_KEEP` its role-class snapshots cover the replaced boxes,
// which every node drops. Three: after two the bodies cost about twice the snapshot, on the
// trigger's edge (spec/sync-compaction.md §1), so whether it fires turns on the boxes' sizes. Node 3, granted afterwards, holds what the others hold and judges every
// commit as they do (the reference), reading t.
#[test]
#[ignore = "interim delete keys: a `keys.0` snapshot drops the bodies placing keys later commits list, so a newcomer holds them miskeyed (notes/dependence-proposal.md, Build order 2a, open); back with delete keys gone"]
fn a_reader_joining_after_role_compaction_judges_alike_spec_commits_5() {
    use crate::harness::Step::*;
    use crate::harness::history::{Gives, check, value_ak, world_of};
    let mut w = world_of(0, 4, 4);
    let _ = crate::harness::play(&mut w, &[New(0), Grant(0, 0, 2, Gives::Writes), Write(2, 0), Run, Grant(0, 0, 1, Gives::Reads), Run, Remove(0, 0, crate::harness::history::Holder::Node(1)), Run, Grant(0, 0, 1, Gives::Reads), Run, Remove(0, 0, crate::harness::history::Holder::Node(1)), Run, Grant(0, 0, 1, Gives::Reads), Run, Remove(0, 0, crate::harness::history::Holder::Node(1)), Write(2, 0), Run], String::new());
    let t = w.history.things[0].0;
    let secrets = osis_base::Ak::new("secrets.0").unwrap();
    let before = w.engine(0).held_bodies(&t, &secrets);
    w.advance(osis_base::format::ROLE_KEEP_MS + 1_000);
    w.run();
    let _ = crate::harness::play(&mut w, &[Write(0, 0), Run], String::new());
    assert!(w.engine(0).held_bodies(&t, &secrets) < before, "node 0 dropped replaced `secrets.0` bodies");
    let _ = crate::harness::play(&mut w, &[Grant(0, 0, 3, Gives::Reads), Run, Strong(3, None, 0), Run], String::new());
    assert_eq!(w.engine(3).get(&t, &value_ak()).unwrap(), w.engine(0).get(&t, &value_ak()).unwrap(), "node 3 reads t");
    check(&mut w);
}

// spec/crypto.md §4 (State at a cut: a record whose minting lies below the cut goes as a
// certificate), spec/commits.md §4 (Records: a held strong awaits its target's record): a dependent
// thing p under t (carried under t's unit, as a chat's messages are) written before node 1's
// grant without history on t (told by a locator): node 1 reads p's current value through t's unit, and no earlier
// write of it. Its record rides in p's minting, below the cut, so it reaches node 1 only by a
// record blob, which node 1 learns for t's strong to p. A thing q made after the cut is minted
// above it: its record goes in its minting alone.
#[test]
#[ignore = "step 3 piece 1 (notes/dependence-proposal.md Build order): a dependent carried under its parent's unit"]
fn a_from_now_grantee_reads_a_dependent_thing_minted_with_it_spec_crypto_4() {
    use crate::harness::Step::*;
    use crate::harness::history::{value_ak, world_of};
    let mut w = world_of(0, 2, 2);
    let _ = crate::harness::play(&mut w, &[New(0), NewIn(0, 0), Write(0, 1), Run], String::new());
    let (t, p) = (w.history.things[0].0, w.history.things[1].0);
    assert!(w.engine(0).unit_tid_of(&p).unwrap().is_none(), "p is dependent");
    let before: Vec<osis_base::CommitId> = w.history.values.values().copied().collect();
    let now = w.engine(0).get(&p, &value_ak()).unwrap().expect("a current value");
    let a1 = w.node(1).account.unwrap();
    w.write(0, |e| e.grant_with(&t, &a1, &grant(Role::Read), osis_engine::flows::grants::History::None)).unwrap();
    w.tell(0, t, a1);
    w.run();
    let _ = crate::harness::play(&mut w, &[Strong(1, None, 0), Run], String::new());
    assert_eq!(w.engine(1).get(&p, &value_ak()).unwrap(), Some(now), "p's current state");
    for c in &before {
        let e = w.engine(1);
        let parts = e.body(c).unwrap().map(|b| b.parts).unwrap_or_default();
        assert!(!e.header(c).is_some_and(|h| parts.iter().any(|ai| h.aspects.get(*ai).is_some_and(|a| a.ak == value_ak()))), "node 1 holds a write from before its grant");
    }
    let _ = crate::harness::play(&mut w, &[NewIn(0, 0), Run], String::new());
    let q = w.history.things[2].0;
    assert!(w.engine(1).get(&q, &value_ak()).unwrap().is_some(), "q, made after the cut");
    let s = Unit::thing(w.engine(0).unit_tid_of(&t).unwrap().unwrap());
    let records = w.engine(0).certificate_records(&s).unwrap();
    assert!(records.contains(&p) && !records.contains(&q), "p's record goes as a certificate, q's in its minting");
}


