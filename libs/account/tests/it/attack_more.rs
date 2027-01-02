//! What a member of a team learns of the others' accounts and nodes, and what a contact learns as time goes by (notes/permissions.md,
//! What is asked of it, 1): all it was sent and all its store ever held is searched. That the home a thing was made from shows is known
//! (issues/blind-store-learns-past-promise.md).

use osis::internals::Internals as _;
use crate::stories::*;
use crate::{clock, drive, opening, person};
use osis::internals::ManualNet;
use osis::{Role, RoleOpts};
use osis_account::Realm;

// Ann has two nodes, Ben one; Cat, a hostile member of their team with one node and no account, keeps all it is given. Ann's nodes come
// and go, texts are written by each, Ben is put out, then Cat
#[test]
fn a_member_learns_no_node_of_the_others() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let frames = listened(&net);
    net.expect(|_, _| true);
    let (ann, aa, _) = person(&net, 1, &c);
    let two = crate::join(&net, &ann, &aa, opening(&net, 2, &c, Vec::new()));
    two.listen(&["peer://127.0.0.2:1"]).unwrap();
    let (ben, ab, _) = person(&net, 3, &c);
    net.run();
    let ben_is = drive(&net, aa.realm().add_contact(&ann, &ab.realm().contact_link(&ben, None).unwrap())).unwrap();
    let team = Realm::make(&ann, aa.realm(), "Team").unwrap();
    ann.set_role(team.thing(), ben_is, crate::full(Role::Admin), Default::default()).unwrap();
    drive(&net, ben.redeem(&ann.locator(team.thing()).unwrap(), ab.home())).unwrap();
    net.run();
    let cat = stranger(&net, 4, &c);
    let link = ann.make_link(team.thing(), Role::Write, aa.home(), Default::default()).unwrap();
    drive(&net, cat.db.redeem(&link, cat.db.node_root())).unwrap();
    net.run();
    let mut w = ann.write();
    let doc = w.create(team.actor(), None).unwrap();
    w.at(team.home(), osis::core::HOLDS).add(&osis::Strong(doc)).unwrap();
    w.commit().unwrap();
    keep(&ann, doc);
    net.run();
    for (i, db) in [&two, &ben, &cat.db, &ann].into_iter().enumerate() {
        net.advance(1_000);
        write(db, doc, &format!("text {i}"));
        net.run();
        assert_eq!(reads(&cat.db, doc), Some(format!("text {i}")));
    }
    // what Ann does with its own nodes shows as new keys alone
    aa.revoke_node(&ann, two.actor(), RoleOpts::default()).unwrap();
    net.run();
    net.advance(1_000);
    write(&ann, doc, "after a node of Ann's went");
    net.run();
    assert_eq!(reads(&cat.db, doc).as_deref(), Some("after a node of Ann's went"));
    ann.set_role(team.thing(), ben_is, None, RoleOpts::default()).unwrap();
    net.run();
    ann.set_role(team.thing(), cat.db.actor(), None, RoleOpts::default()).unwrap();
    net.run();
    net.advance(60_000);
    net.run();
    let names = [node(&ann, "Ann's first"), node(&two, "Ann's second"), node(&ben, "Ben's"), vec![tid("Ann's account", aa.thing()), tid("Ben's account", ab.thing())]].concat();
    assert_eq!(found(&names, &cat, 3, &frames), Vec::<String>::new());
    // (the control: whom the team names it does see)
    assert_eq!(found(&[actor("Ann", aa.actor()), actor("Ben", ab.actor())], &cat, 3, &frames).len(), 2);
}

// A contact of Ann's that shares one thing, for a long time: Ann pairs nodes and revokes them, makes a team, other contacts, things and
// links. The contact sees new keys, and no name of any of it
#[test]
fn a_contact_learns_nothing_more_as_time_goes_by() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let frames = listened(&net);
    net.expect(|_, _| true);
    let (ann, aa, _) = person(&net, 1, &c);
    let cat = stranger(&net, 2, &c);
    let shared = crate::account::make(&ann, &aa, "shared");
    let link = ann.make_link(shared, Role::Write, aa.home(), Default::default()).unwrap();
    drive(&net, cat.db.redeem(&link, cat.db.node_root())).unwrap();
    net.run();
    let (ben, ab, _) = person(&net, 3, &c);
    let ben_is = drive(&net, aa.realm().add_contact(&ann, &ab.realm().contact_link(&ben, None).unwrap())).unwrap();
    let mut names = [node(&ann, "Ann's first"), node(&ben, "Ben's"), vec![tid("Ann's account", aa.thing()), actor("Ben", ben_is)]].concat();
    for n in 0..3 {
        let db = crate::join(&net, &ann, &aa, opening(&net, 10 + n, &c, Vec::new()));
        net.run();
        write(&db, shared, &format!("by node {n}"));
        let team = Realm::make(&ann, aa.realm(), "Team").unwrap();
        ann.set_role(team.thing(), ben_is, crate::full(Role::Write), Default::default()).unwrap();
        let own = crate::account::make(&ann, &aa, "own");
        net.run();
        names.extend(node(&db, "a later node"));
        names.extend([tid("a team", team.thing()), actor("a team's actor", team.actor()), tid("a thing of its own", own)]);
        aa.revoke_node(&ann, db.actor(), RoleOpts::default()).unwrap();
        net.run();
        net.advance(3_600_000);
        write(&ann, shared, &format!("after {n}"));
        net.run();
        assert_eq!(reads(&cat.db, shared), Some(format!("after {n}")));
    }
    assert_eq!(found(&names, &cat, 1, &frames), Vec::<String>::new());
}
