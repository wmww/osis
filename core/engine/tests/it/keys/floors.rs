//! Grants without history (spec/keys.md §8, §11): what an actor reads that was let in from now on alone.

use super::*;

// §8, §11: one granted without history reads what stands, and opens nothing written before; another granted with it later reads it all
#[test]
fn a_grant_without_history() {
    let mut w = shared(4, &[("#3", Write)]);
    let before = w.writes(3, "t", "one").unwrap();
    w.tell();
    w.grants_anew(0, "t", "#1", Read);
    w.tell();
    w.all_read("t", &[1], "one");
    assert!(!w.opens(1, &before));
    let after = w.writes(3, "t", "two").unwrap();
    w.tell();
    w.all_read("t", &[1], "two");
    assert!(w.opens(1, &after));
    w.grants(0, "t", "#2", Read);
    w.tell();
    assert!(w.opens(2, &before), "one granted with history reads from before");
    assert!(!w.opens(1, &before), "and gives the first nothing of it");
    // nor does any later key: a revoke's, one more such grant's
    w.revokes(0, "t", "#2").unwrap();
    w.tell();
    w.writes(3, "t", "three").unwrap();
    w.tell();
    w.all_read("t", &[0, 1, 3], "three");
    w.shut();
}

// §11: what the granter had not heard of is in no snapshot of its: another writer writes one that has it
#[test]
fn a_write_made_beside_a_grant_without_history() {
    let mut w = shared(3, &[("#2", Write)]);
    let beside = w.writes(2, "t", "beside").unwrap();
    w.grants_anew(0, "t", "#1", Read);
    w.tell();
    assert!(!w.opens(1, &beside));
    w.all_read("t", &[0, 1, 2], "beside");
    w.shut();
}

// §8, §9: a key whose record went as spent keeps the floor of the key that carries it. Made after a grant without history, it is
// carried whole by the next, and one granted with history later opens what was written under it as it was sealed
#[test]
fn a_spent_key_keeps_its_floor() {
    let mut w = shared(6, &[]);
    w.grants_anew(0, "t", "#1", Read);
    w.tell();
    w.given(&[("t", "#3", Read), ("t", "#4", Read), ("t", "#5", Read)]);
    w.revokes(0, "t", "#3").unwrap();
    let under = w.writes(0, "t", "under it").unwrap();
    w.tell();
    let t = w.is("t");
    let k = w.nodes[0].engine.current_keys(&t);
    // it is carried by the next, and that by the one after: neither's record is left
    for g in ["#4", "#5"] {
        w.revokes(0, "t", g).unwrap();
        w.writes(0, "t", &format!("later than {g}")).unwrap();
        w.tell();
    }
    w.grants(0, "t", "#2", Read);
    w.tell();
    assert!(k.iter().all(|k| w.nodes[2].engine.opens(&t, k) && w.nodes[1].engine.opens(&t, k)));
    assert!(w.opens(1, &under) && w.opens(2, &under));
    w.shut();
}

// §2 Freezing, §8: a grant without history on a thing still derived makes one key that counts at once
#[test]
fn a_grant_without_history_on_a_derived_thing() {
    let mut w = shared(2, &[]);
    let before = w.writes(0, "t", "one").unwrap();
    let was = on_t(&mut w).len();
    w.grants_anew(0, "t", "#1", Read);
    assert_eq!(on_t(&mut w).len() - was, 1, "one role commit");
    w.tell();
    assert!(!w.opens(1, &before));
    w.all_read("t", &[1], "one");
    w.shut();
}

fn on_t(w: &mut World) -> Vec<Package> {
    let t = w.is("t");
    on(&mut w.nodes[0], &t)
}

// §8: a grant's floor is its writer's word. One above every key's leaves nothing due for ever
#[test]
fn a_grant_with_a_floor_above_every_key() {
    let mut w = shared(4, &[("#1", Admin), ("#2", Write)]);
    w.grants_with(1, "t", "#3", &ct::Grant { floor: osis_schema::codec::Uint::new(1 << 40), ..grant(Read) }, History::All);
    w.tell();
    let before = w.rotations(0, "t");
    w.writes(2, "t", "two").unwrap();
    w.tell();
    assert!(w.rotations(0, "t") - before < 3);
    w.all_read("t", &[0, 1, 2], "two");
}

// §8 The floor of an actor: whoever was let in without history lets nobody read more than it does, itself among them
#[test]
fn one_without_history_hands_on_none() {
    let mut w = shared(4, &[]);
    let before = w.writes(0, "t", "one").unwrap();
    w.tell();
    w.grants_anew(0, "t", "#1", Admin);
    w.tell();
    w.grants(1, "t", "#2", Read);
    // whatever it writes of the floor
    let two = w.who("#3");
    let t = w.is("t");
    let me = w.who("#1");
    let pass = w.nodes[1].engine.open_pass();
    w.show(1, two);
    w.nodes[1].engine.grant_by(&t, two, &grant(Read), me).unwrap();
    w.nodes[1].engine.close_pass(pass).unwrap();
    w.did(1, crate::common::ear::Act::Role(t, two, Some(Read)));
    w.tick();
    w.tell();
    for i in [1, 2, 3] {
        assert!(!w.opens(i, &before), "node {i}");
        w.all_read("t", &[i], "one");
    }
}

// spec/actors.md §7 Named again: who joins the thing behind an actor without history acts as it, and reads on. (From before too, by
// the actor's keys, as it is meant: issues/design-pass.md)
#[test]
fn a_grant_without_history_behind_an_actor() {
    for sealed in [false, true] {
        let mut w = World::new(3);
        w.make(0, "A", "#0", &[1]);
        w.actor(0, "F", "A");
        w.make(0, "d", "F", &[1, 2]);
        if sealed {
            w.grants(0, "d", "#2", Read);
        }
        let own = w.writes(0, "A", "of A").unwrap();
        w.writes(0, "d", "one").unwrap();
        w.tell();
        w.grants_anew(0, "A", "#1", Write);
        w.tell();
        w.all_read("d", &[1], "one");
        w.writes(1, "d", "two").unwrap();
        w.tell();
        w.all_read("d", &[0, 1], "two");
        assert!(!w.opens(1, &own), "nothing of A itself");
        w.shut();
    }
}

// The same where the actor is made after, and who is let in is an actor itself: whoever has write on A from now on mints with F, and
// writes it
#[test]
fn one_without_history_mints_with_an_actor_made_since() {
    for (through, purges) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut w = World::new(3);
        w.make(1, "B", "#1", &[]);
        w.actor(1, "G", "B");
        w.make(0, "A", "#0", &[1, 2]);
        w.tell();
        let who = if through { "G" } else { "#1" };
        w.writes(0, "A", "of A").unwrap();
        w.grants_anew(0, "A", who, Write);
        w.tell();
        if purges {
            let mut m = Mutation::new();
            m.purge(osis_commit::PurgeItem::Aspect { tid: w.is("A"), ak: REG.name() });
            w.nodes[1].engine.commit(m).unwrap().unwrap();
            w.tick();
            w.tell();
            w.writes(1, "A", "its own").unwrap();
            w.tell();
        }
        w.actor(0, "F", "A");
        w.tell();
        let (a, f) = (w.is("A"), w.who("F"));
        assert!(w.nodes[1].engine.actors_of(&a).contains(&f), "through {through}, purges {purges}");
        w.make(1, "d", "F", &[0]);
        w.writes(1, "d", "one").unwrap();
        w.tell();
        w.all_read("d", &[0, 1], "one");
        w.shut();
    }
}

// §11 Writes that expire: one granted without history reads a value that ends while it lasts, and what it lies over after
#[test]
#[ignore = "issues/values-that-end-without-history.md"]
fn repro_one_without_history_reads_a_value_that_ends() {
    const HOUR: u64 = 3_600_000;
    let mut w = shared(2, &[]);
    w.writes(0, "t", "lasting").unwrap();
    let t = w.is("t");
    let mut m = Mutation::new();
    m.set(t, &REG, &s("brief")).unwrap();
    m.expires(t, &REG, osis_base::Time(w.nodes[0].engine.wall().0 + 3 * HOUR)).unwrap();
    w.nodes[0].engine.commit(m).unwrap();
    w.tick();
    w.grants_anew(0, "t", "#1", Read);
    w.tell();
    w.all_read("t", &[0, 1], "brief");
    w.nodes.iter_mut().for_each(|p| { p.clock.advance(4 * HOUR); p.tick().unwrap(); });
    w.all_read("t", &[0, 1], "lasting");
}
