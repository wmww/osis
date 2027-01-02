//! Flows between nodes of different accounts end to end through the product's sync, nothing
//! carried by hand after the contact exchange (`introduce`).

use crate::harness::grant;
use osis_base::{Role, Value};
use osis_engine::Mutation;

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
    let a1 = w.actor(1);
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
