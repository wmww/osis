//! One world with everyone the ears are for (harness, `World::heard`): who was removed two levels up, a blind store, one
//! who is nobody, and the two sides of a fork at a store. (Who came by a link that ended: links.rs.) The ears judge it at each
//! quiet; here it is said what each should have opened, so that they are known to hear.

use crate::harness::{World, grant};
use osis_base::{CommitId, Role, Tid, Value};
use osis_engine::Mutation;
use osis_engine::flows::Lowering;

impl World {
    /// Node `i` writes a value of its own name on `t`, so that nothing covers it, and all is told.
    fn says(&mut self, i: usize, t: Tid, v: &str) -> CommitId {
        let c = self.write(i, |e| {
            let mut m = Mutation::new();
            m.set(t, &osis_base::Ak::new(format!("u:{v}.0")).unwrap(), &Value::Str(v.into())).unwrap();
            e.commit(m).unwrap().unwrap()
        });
        self.run();
        c
    }

    fn removes(&mut self, i: usize, t: Tid, who: Tid) {
        self.write(i, |e| e.lower(&t, &Lowering { actor: who.into(), new: None, retain: None })).unwrap();
    }
}

#[test]
fn nobody_opens_what_it_may_not() {
    let mut w = World::new(0);
    for _ in 0..4 {
        w.add_node();
    }
    w.cap = crate::harness::WIDE_CAP;
    w.expect(|_, _| true);
    let who: Vec<Tid> = (0..4).map(|i| w.node(i).account.unwrap()).collect();
    let mint = |w: &mut World, actor: bool| {
        w.write(0, |e| {
            let (me, mut m) = (e.tid(), Mutation::new());
            let t = if actor { e.new_actor_in(&mut m, me) } else { e.new_thing(&mut m, me) };
            e.commit(m).unwrap();
            t
        })
    };
    // t is M's, M is read by G, G by node 3; node 1 is an admin of M, node 2 keeps t in a blind store
    let [m, g, t] = [true, true, false].map(|a| mint(&mut w, a));
    for (on, to, role) in [(m, who[1], Role::Admin), (m, g, Role::Read), (g, who[3], Role::Read), (t, m, Role::Admin), (t, who[2], Role::Sync), (m, who[2], Role::Sync)] {
        w.told(0, on, to, &grant(role)).unwrap();
    }
    w.run();
    // what is held, a strong says
    for i in [1, 2, 3] {
        for x in [t, m, g] {
            w.write(i, |e| e.hold(osis_base::Strong(x))).unwrap();
        }
    }
    let first = w.says(0, t, "first");
    w.removes(0, g, who[3]);
    w.run();
    let second = w.says(0, t, "second");
    let heard = |w: &World, c: &CommitId| (0..5).map(|p| w.ears.opens_of(p, c)).collect::<Vec<_>>();
    assert_eq!(heard(&w, &first), [true, true, false, true, false], "the admins, and the reader");
    assert_eq!(heard(&w, &second), [true, true, false, false, false]);
    // each side of a fork of M alone with its own; then both at the store, which gives neither the other's
    for i in [1, 2, 3] {
        w.partition(0, i);
    }
    w.partition(1, 2);
    w.removes(0, m, who[1]);
    w.removes(1, m, who[0]);
    w.removes(1, t, m);
    w.run();
    w.heal();
    w.partition(0, 1);
    w.run();
    let third = w.says(0, t, "third");
    assert_eq!(heard(&w, &third), [true, false, false, false, false], "node 1 is out of M there");
}
