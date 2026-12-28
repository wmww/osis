//! Flows between nodes of different accounts end to end through the product's sync, nothing
//! carried by hand after the contact exchange (`introduce`).

use crate::harness::{World, grant};
use osis_base::{Role, Value};
use osis_engine::Mutation;
use osis_engine::sync::Unit;
use osis_engine::flows::Lowering;

// spec/sync-opens.md §6 Telling: node 0 revokes node 2 from t and writes. Node 2 shares t with node 0 and
// with node 1, which keeps it in a blind store and may be behind: each answers by its own grants, and
// node 2 goes quiet.
#[test]
fn a_revoked_reader_asking_two_sources_at_two_heads_goes_quiet() {
    use crate::harness::history::{Gives, three};
    let (mut w, t, _) = three(Gives::Reads, 1);
    w.expect_lost(2);
    let a2 = w.node(2).account.unwrap().actor;
    w.write(0, |e| {
        e.lower(&t, &Lowering { actor: a2.into(), new: None, retain: None })?;
        let mut m = Mutation::new();
        m.set(t, &osis_base::Ak::new("u:w.0").unwrap(), &Value::Str("after".into())).unwrap();
        e.commit(m)
    })
    .unwrap();
    w.run();
    assert_eq!(w.engine(2).get(&t, &osis_base::Ak::new("u:w.0").unwrap()).ok().flatten(), None, "node 2 reads nothing written after its revoke");
}

// spec/sync-judgement.md §4 (own store: what is logged together goes in `ts` order): node 0 writes
// an aspect of t, revokes node 2's account from t, and writes other aspects of t (none covering
// another), all before its sync steps: one sync logs them all under S, in the order made. Enough writes that their commit IDs
// do not sort in that order (asserted), so logging in ID order fails this.
#[test]
fn a_revoke_is_logged_before_what_was_written_after_it() {
    use crate::harness::history::{Gives, three};
    let (mut w, t, s) = three(Gives::Reads, 1);
    w.expect_lost(2);
    let s = Unit::kept(s);
    let a2 = w.node(2).account.unwrap().actor;
    let made: Vec<osis_base::CommitId> = w.write(0, |e| {
        let write = |e: &mut osis_engine::Engine, i: usize| {
            let mut m = Mutation::new();
            m.set(t, &osis_base::Ak::new(format!("u:w{i}.0")).unwrap(), &Value::Str(format!("write {i}"))).unwrap();
            e.commit(m).unwrap().unwrap()
        };
        let mut made = vec![write(e, 0)];
        made.push(e.lower(&t, &Lowering { actor: a2.into(), new: None, retain: None }).unwrap().commits[0]);
        for i in 1..6 {
            made.push(write(e, i));
        }
        made
    });
    let mut by_id = made.clone();
    by_id.sort();
    assert_ne!(by_id, made, "the commit IDs sort in the order made: this reaches nothing");
    w.run();
    let log = w.store(0).read_sync(&s, None, usize::MAX).unwrap().events;
    let at = |w: &mut World, x: osis_base::CommitId| {
        log.iter().find(|e| matches!(e.event, osis_store::NodeEvent::Added(_, b) if w.engine(0).blob_commit(&b) == Some(x))).expect("an own entry under S").pos
    };
    let logged: Vec<_> = made.iter().map(|c| at(&mut w, *c)).collect();
    assert!(logged.windows(2).all(|p| p[0] < p[1]), "logged in the order made: {logged:?}");
}

// notes/accounts.md, spec/permissions.md §1: a node paired to an account pairs another
// (pairing): the third node is granted on D and joins (`paired`), reading the rotation that
// added the second.
#[test]
fn a_paired_node_pairs_another() {
    let mut w = crate::harness::siblings();
    let n = w.pair(2);
    w.run();
    assert_eq!(w.engine(n).settings_thing().unwrap(), w.node(1).account.map(|a| a.thing), "the third node acts for the account");
}

// spec/keys.md §8, §10, §11, notes/history-less-grant.md (What
// a newcomer gets): node 0 writes t twice, then grants node 1's account read without
// history (told by a locator); node 1 holds t. Through only sync it reads t's current value, holds no body carrying
// an earlier write of it, and reads what node 0 writes next.
#[test]
fn a_from_now_grantee_reads_the_current_state_and_no_earlier_write() {
    use crate::harness::Step::*;
    use crate::harness::history::{value_ak, world_of};
    let mut w = world_of(0, 2, 2);
    crate::harness::play(&mut w, &[New(0), Write(0, 0), Run]);
    let t = w.history.things[0].0;
    let before: Vec<(String, osis_base::CommitId)> = w.history.values.clone().into_iter().collect();
    assert_eq!(before.len(), 2, "two writes before the grant");
    let now = w.engine(0).get(&t, &value_ak()).unwrap().expect("a current value");
    let a1 = w.node(1).account.unwrap().actor;
    w.grants_with(0, t, a1, &grant(Role::Read), osis_engine::flows::grants::History::None).unwrap();
    w.tell(0, t, a1);
    w.run();
    crate::harness::play(&mut w, &[Strong(1, None, 0), Run]);
    assert_eq!(w.engine(1).get(&t, &value_ak()).unwrap(), Some(now), "the current state");
    for (v, c) in &before {
        let held = w.engine(1).held_body_ids(&t, &value_ak()).contains(c);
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

