//! The public in sync (spec/sync-set.md §2 T's keys open; spec/sync-opens.md §4-§5; spec/wire.md
//! §10 locators): what the public reads
//! is carried whole by every unit whose strongs reach it, entered by readers served only that
//! unit, and opened by anyone holding a locator.

use crate::harness::history;
use crate::harness::{World, contacts, grant, hold, make, two_nodes};
use osis_base::{ActorId, Role, Tid};

/// A thing of node 0's that the public has `role` on.
fn opened(w: &mut World, role: Role) -> Tid {
    let p = make(w, 0);
    w.write(0, |e| e.grant(&p, ActorId::PUBLIC, &grant(role))).unwrap();
    p
}

/// T (node 0's, kept in a blind store by node 1, read by node 2) strongs P, a thing node 0 made public. Node 2 reaches
/// node 1 alone, which keeps T in a blind store: whatever node 2 reads of P it reads from T's unit.
fn reaching_public() -> (World, Tid, Tid) {
    let (mut w, t, _) = history::three(Role::Read, 1);
    let p = opened(&mut w, Role::Read);
    w.strong(0, t, p, true);
    w.partition(0, 2);
    w.run();
    (w, t, p)
}

// spec/permissions.md §1.1: the public's revoke is carried while a strong reaches the
// thing, and the public's departure rotates read as any. Node 0 revokes the public from P and
// writes again while cut off from node 2, whose one source is node 1's store of T. P's revoke is
// P's own role entry, under P's unit, which node 1 does not keep: until it reaches node 2,
// node 2's view still carries P in T's unit (spec/sync-judgement.md §1 Retag: each
// node by its own view), and it reads nothing written since. Once node 0 is back the revoke
// reaches node 2 and P leaves T's unit there as at node 0 (model control `WhileRead`: without the
// revoke it would keep P in the unit).
#[test]
fn revoking_the_public_ends_what_a_reader_of_the_referrer_reads() {
    let (mut w, t, p) = reaching_public();
    w.expect_lost(2);
    w.lower(0, p, ActorId::PUBLIC, None);
    w.set_value(0, p, "p2");
    w.run();
    assert!(!w.engine(0).carrying(&p).unwrap().contains(&osis_engine::sync::Unit::Thing(t)), "P left T's unit at its logger");
    assert_ne!(w.value(2, p).as_deref(), Some("p2"), "nothing written since the revoke");
    w.heal();
    w.run();
    assert!(!w.engine(2).carrying(&p).unwrap().contains(&osis_engine::sync::Unit::Thing(t)), "and at the reader, once the revoke reaches it");
    assert_ne!(w.value(2, p).as_deref(), Some("p2"), "nothing written since the revoke");
}

// spec/links.md §2 (First contact): node 1
// redeems a locator of P while node 0 is unreachable and restarts: the redeem goes on from its
// kept row (as a share link's), and once node 0 is back node 1 reads P.
#[test]
fn a_public_redeem_goes_on_across_a_restart() {
    let mut w = two_nodes();
    let p = opened(&mut w, Role::Read);
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.partition(0, 1);
    assert_eq!(w.redeem_any(1, &link), osis_sync::types::Waiting::Pending);
    w.advance(1_000);
    w.power_off(1);
    w.power_on(1);
    w.advance(1);
    assert!(w.locating(1, &p), "kept across the restart");
    w.heal();
    w.run();
    assert_eq!(w.value(1, p), w.value(0, p), "read by the locator");
    assert!(!w.locating(1, &p), "redeemed");
    w.power_off(1);
    w.power_on(1);
    w.run();
    assert!(!w.locating(1, &p), "nothing kept once redeemed");
}

// spec/keys.md §12 (Lost: a node keeps what its roles give), spec/permissions.md §1.1: node
// 1 redeems a locator of P and holds Q, public too, by its account's read. The public is revoked
// from both, P's revoke written while node 1's redemption of it is in flight: node 1 reads P no
// more, Q still.
#[test]
fn the_publics_revoke_ends_what_it_alone_gave() {
    let mut w = contacts();
    let [p, q] = [0; 2].map(|_| opened(&mut w, Role::Read));
    w.share(0, q, 1, Role::Read);
    hold(&mut w, 1, q);
    w.run();
    let link = w.locator(0, p).expect("P is public");
    w.redeem_any(1, &link);
    for t in [p, q] {
        w.lower(0, t, ActorId::PUBLIC, None);
    }
    w.run();
    assert_eq!(w.value(1, p), None, "P read after the public's revoke");
    assert_eq!(w.value(1, q), w.value(0, q), "Q read by the account's grant");
}


// spec/sync-opens.md Properties (a reader of the public's): node 1 reads what node 0 opened to the public by a locator, and where it may
// writes it as the public, twice, over a restart; then it is told of the revoke. In no frame it sends does an actor of its own stand, its
// account's among them, nor a name it is found by.
#[test]
fn who_comes_as_the_public_shows_no_actor_of_its_own() {
    for role in [Role::Read, Role::Write] {
        let mut w = two_nodes();
        w.net.said = Some(Default::default());
        let p = opened(&mut w, role);
        w.run();
        let link = w.locator(0, p).expect("P is held");
        w.redeem_any(1, &link);
        w.run();
        let by = usize::from(role == Role::Write);
        for v in ["one", "two"] {
            w.set_value(by, p, v);
            w.run();
            assert_eq!(w.value(1 - by, p).as_deref(), Some(v), "{role:?}");
            w.power_off(1);
            w.power_on(1);
            w.run();
        }
        w.expect_lost(1);
        w.lower(0, p, ActorId::PUBLIC, None);
        w.run();
        let own: Vec<[u8; 32]> = w.engine(1).names().into_iter().flat_map(|(a, n)| [*a.as_bytes(), n]).collect();
        let said: Vec<&Vec<u8>> = w.net.said_on.iter().filter(|(k, _)| k.2 == 1).map(|x| x.1).collect();
        let has = |id: &[u8]| said.iter().any(|p| p.windows(32).any(|x| x == id));
        assert!(own.len() >= 4 && has(ActorId::PUBLIC.as_bytes()), "{role:?}: control: {} names, {} connections", own.len(), said.len());
        assert!(!own.iter().any(|x| has(x)), "{role:?}: it shows who it is");
    }
}
