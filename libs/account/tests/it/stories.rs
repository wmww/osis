//! End to end: what others see and get of an account and of a team, and what a node revoked keeps (notes/accounts.md, What
//! others see, Revoking; spec/actors.md, Properties). Each world is one story.

use crate::account::make;
use crate::{clock, drive, opening, person};
use osis::core::NAME;
use osis::internals::core_types::NotificationKind as N;
use osis::internals::{ManualClock, ManualNet, record_history};
use osis::{ActorId, MemStore, Osis, Role, RoleOpts, Store, Tid};
use osis_account::{Account, Realm};
use std::sync::{Arc, Mutex};

/// A node on a net whose store keeps all it is given.
pub struct Kept {
    pub db: Osis,
    store: MemStore,
}

/// Everything sent to and from each place on the net, as it went.
pub type Frames = Arc<Mutex<Vec<(usize, usize, Vec<u8>)>>>;

pub fn listened(net: &ManualNet) -> Frames {
    let frames = Frames::default();
    let f = frames.clone();
    net.hold(move |m| {
        f.lock().unwrap().push((m.from, m.to, m.msg.encode()));
        false
    });
    frames
}

pub fn stranger(net: &ManualNet, seed: u64, c: &Arc<ManualClock>) -> Kept {
    let o = opening(net, seed, c, Vec::new());
    let Store::Memory(store) = o.store.clone() else { unreachable!() };
    record_history(&store);
    let db = osis::internals::create(o).unwrap();
    db.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    Kept { db, store }
}

/// What names a node, as bytes: its node root, its actor and that one's key.
pub fn node(db: &Osis, name: &str) -> Vec<(String, Vec<u8>)> {
    let id = osis::internals::with_engine(db, |e| e.identity().key().id().0.to_vec());
    vec![tid(&format!("{name}'s root"), db.node_root()), actor(&format!("{name}'s actor"), db.node_actor()), (format!("{name}'s key"), id)]
}

pub fn tid(name: &str, t: Tid) -> (String, Vec<u8>) {
    (name.into(), t.as_bytes().to_vec())
}

pub fn actor(name: &str, a: ActorId) -> (String, Vec<u8>) {
    (name.into(), a.as_bytes().to_vec())
}

/// Which of `names` are found in what node `at` was sent, or in anything its store ever held.
pub fn found(names: &[(String, Vec<u8>)], x: &Kept, at: usize, frames: &Frames) -> Vec<String> {
    let sent = frames.lock().unwrap();
    let mut all: Vec<&[u8]> = sent.iter().filter(|f| f.1 == at).map(|f| &f.2[..]).collect();
    let stored = osis::internals::forensic(&x.db, &x.store).unwrap();
    all.extend(stored.iter().map(|r| &r.plain[..]));
    assert!(sent.iter().any(|f| f.1 == at) && !stored.is_empty());
    let has = |n: &[u8]| all.iter().any(|b| b.windows(n.len()).any(|w| w == n));
    names.iter().filter(|(_, n)| has(n)).map(|x| x.0.clone()).collect()
}

pub fn write(db: &Osis, t: Tid, v: &str) {
    let mut w = db.write();
    w.at(t, NAME).set(&v.to_string()).unwrap();
    w.commit().unwrap();
}

/// `t` keeps every write, so what changed it last is told whatever was compacted.
pub fn keep(db: &Osis, t: Tid) {
    let entry = osis::core::RetentionEntry { history: Some(osis::History::Forever), ..Default::default() };
    let mut w = db.write();
    w.at(t, osis::core::RETENTION).set(&osis::core::RetentionSetting { default: Some(entry), ..Default::default() }).unwrap();
    w.commit().unwrap();
}

pub fn reads(db: &Osis, t: Tid) -> Option<String> {
    db.at(t, NAME).get().unwrap()
}

/// Node `seed` with an account, one paired into it (places 0 and 1), and a stranger (place 2) that joined a thing of the
/// account's by a link, at write.
struct World {
    net: ManualNet,
    frames: Frames,
    one: Osis,
    two: Osis,
    account: Account,
    out: Kept,
    shared: Tid,
}

fn world() -> World {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let frames = listened(&net);
    let (one, account, _) = person(&net, 1, &c);
    let two = crate::join(&net, &one, &account, opening(&net, 2, &c, Vec::new()));
    two.listen(&["peer://127.0.0.2:1".parse().unwrap()]).unwrap();
    net.run();
    let out = stranger(&net, 3, &c);
    let shared = make(&one, &account, "first");
    keep(&one, shared);
    let link = one.make_link(shared, Role::Write, account.home(), Default::default()).unwrap();
    assert_eq!(drive(&net, out.db.redeem(&link, out.db.node_root())).unwrap(), shared);
    net.run();
    World { net, frames, one, two, account, out, shared }
}

// promise: opaque
// The outsider sees one person: each node's writes by the account's actor, and nowhere, in what it was sent or stored, a
// node root, a node's actor, its keys or the account.
#[test]
fn an_outsider_sees_a_person_and_no_node() {
    let w = world();
    for (db, v) in [(&w.one, "by one"), (&w.two, "by two")] {
        // (`changed` goes by the millisecond)
        w.net.advance(1_000);
        write(db, w.shared, v);
        w.net.run();
        assert_eq!(reads(&w.out.db, w.shared).as_deref(), Some(v));
        let s = crate::last(&w.out.db, w.shared);
        assert_eq!((s.author, s.behind), (w.account.actor(), vec![]));
        for own in [&w.one, &w.two] {
            assert_eq!(crate::last(own, w.shared).behind, [db.node_actor()], "the person's own nodes know which");
        }
    }
    write(&w.out.db, w.shared, "by the outsider");
    w.net.run();
    for db in [&w.one, &w.two] {
        assert_eq!(reads(db, w.shared).as_deref(), Some("by the outsider"));
    }
    let on = w.out.db.at(w.shared, osis::core::GRANTS).get().unwrap().unwrap_or_default();
    assert!(on.contains_key(&w.account.actor()) && on.contains_key(&w.out.db.author()));
    let names = [node(&w.one, "one"), node(&w.two, "two"), vec![tid("the account", w.account.thing())]].concat();
    assert_eq!(found(&names, &w.out, 2, &w.frames), Vec::<String>::new());
    // (the search finds what is there)
    let there = [actor("the actor", w.account.actor())];
    assert_eq!(found(&there, &w.out, 2, &w.frames), ["the actor"]);
}

// A node revoked with only the revoker up reads and writes nothing new anywhere, the outsider's thing included; the outsider,
// who meets nobody but the revoker, reads and writes on.
#[test]
fn a_revoke_needs_only_the_revoker() {
    let w = world();
    let mine = make(&w.one, &w.account, "mine");
    w.net.run();
    assert_eq!(reads(&w.two, mine).as_deref(), Some("mine"));
    w.net.set_online(1, false);
    w.net.set_online(2, false);
    w.net.advance(1_000);
    w.account.revoke_node(&w.one, w.two.author(), RoleOpts { keep_copy: Some(true), ..Default::default() }).unwrap();
    write(&w.one, w.shared, "after");
    write(&w.one, mine, "mine after");
    // it has not heard, and writes on
    write(&w.two, w.shared, "by the revoked");
    write(&w.two, mine, "mine by the revoked");
    w.net.run();
    w.net.set_online(2, true);
    w.net.run();
    assert_eq!(reads(&w.out.db, w.shared).as_deref(), Some("after"));
    let gone = w.two.node_root();
    w.net.expect(move |n, k| n == gone && matches!(k, N::LostAccess(_) | N::OwnWriteInvalid(_) | N::Refused(_)));
    w.net.set_online(1, true);
    w.net.run();
    write(&w.one, w.shared, "later");
    w.net.run();
    for db in [&w.one, &w.out.db] {
        assert_eq!(reads(db, w.shared).as_deref(), Some("later"));
    }
    assert_eq!(reads(&w.one, mine).as_deref(), Some("mine after"));
    for (t, new) in [(w.shared, ["after", "later"]), (mine, ["mine after", ""])] {
        let has = reads(&w.two, t);
        assert!(!new.iter().any(|n| has.as_deref() == Some(n)), "{has:?}");
        assert_eq!(w.two.role_on(t).unwrap(), None);
    }
    write(&w.out.db, w.shared, "the outsider goes on");
    w.net.run();
    assert_eq!(reads(&w.one, w.shared).as_deref(), Some("the outsider goes on"));
}

// A blind store carries a thing between two nodes of an account that never meet: a write, then a revoke of a third node, and
// what that one had written before. It reads nothing and sees the person and no node.
#[test]
fn a_blind_store_carries_between_nodes_that_never_meet() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let frames = listened(&net);
    // the store is known by the address it gives out, and by nothing it writes
    let store = stranger(&net, 4, &c);
    let addr = store.db.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let one = osis::internals::create(opening(&net, 1, &c, addr.clone())).unwrap();
    one.listen(&["peer://127.0.0.1:1".parse().unwrap()]).unwrap();
    let a = Account::make(&one).unwrap();
    let two = crate::join(&net, &one, &a, opening(&net, 2, &c, addr.clone()));
    let three = crate::join(&net, &one, &a, opening(&net, 3, &c, addr));
    let (sn, served) = (store.db.node_root(), store.db.node_actor());
    let t = make(&one, &a, "first");
    // it joins a thing of theirs, so they know whom to grant. It gets sync on the home and what it holds: not on the account,
    // whose grants would show it the nodes
    let door = make(&one, &a, "door");
    let link = one.make_link(door, Role::Read, a.home(), Default::default()).unwrap();
    drive(&net, store.db.redeem(&link, sn)).unwrap();
    net.run();
    for x in [a.home(), t] {
        one.set_role(x, served, crate::full(Role::Sync), Default::default()).unwrap();
        drive(&net, store.db.redeem(&one.locator(x).unwrap(), sn)).unwrap();
    }
    net.run();
    let up = |on: &[usize]| {
        (0..4).for_each(|i| net.set_online(i, on.contains(&i)));
        net.run();
    };
    up(&[1, 0]);
    write(&one, t, "carried");
    up(&[1, 0]);
    up(&[2, 0]);
    assert_eq!(reads(&two, t).as_deref(), Some("carried"));
    // a commit made in time by one then revoked, known to nobody but the store until it is worded
    up(&[3, 0]);
    write(&three, t, "by the third");
    up(&[3, 0]);
    up(&[1, 0]);
    assert_eq!(reads(&one, t).as_deref(), Some("by the third"));
    a.revoke_node(&one, three.author(), RoleOpts::default()).unwrap();
    up(&[1, 0]);
    up(&[2, 0]);
    assert_eq!(reads(&two, t).as_deref(), Some("by the third"), "worded by the one who had it in time");
    write(&two, t, "by the second");
    up(&[2, 0]);
    up(&[1, 0]);
    assert_eq!(reads(&one, t).as_deref(), Some("by the second"));
    assert_eq!(store.db.role_on(t).unwrap(), Some(Role::Sync));
    assert_eq!(reads(&store.db, t), None);
    let texts = ["carried", "by the third", "by the second"].map(|s| (s.to_string(), s.as_bytes().to_vec()));
    let names = [node(&one, "one"), node(&two, "two"), node(&three, "three"), vec![tid("the account", a.thing())], texts.to_vec()].concat();
    assert_eq!(found(&names, &store, 0, &frames), Vec::<String>::new());
}

// A team of two people and an outsider: the outsider sees the team alone; the team's people know who wrote; one put out
// writes as the team no more.
#[test]
fn an_outsider_sees_a_team_as_one() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let frames = listened(&net);
    let (ann, aa, _) = person(&net, 1, &c);
    let (ben, ab, _) = person(&net, 2, &c);
    let ben_is = drive(&net, aa.realm().add_contact(&ann, &ab.realm().contact_link(&ben, None).unwrap())).unwrap();
    assert_eq!(ben_is, ab.actor());
    let team = Realm::make(&ann, aa.realm(), "Team").unwrap();
    ann.set_role(team.thing(), ben_is, crate::full(Role::Write), Default::default()).unwrap();
    drive(&net, ben.redeem(&ann.locator(team.thing()).unwrap(), ab.home())).unwrap();
    net.run();
    assert_eq!(Realm::of(&ben, team.thing()).unwrap(), Some(team));
    let mut w = ann.write();
    let doc = w.create(team.actor(), None).unwrap();
    w.at(team.home(), osis::core::HOLDS).add(&osis::Strong(doc)).unwrap();
    w.at(doc, NAME).set(&"doc".to_string()).unwrap();
    w.commit().unwrap();
    keep(&ann, doc);
    let out = stranger(&net, 3, &c);
    let link = ann.make_link(doc, Role::Read, team.home(), Default::default()).unwrap();
    drive(&net, out.db.redeem(&link, out.db.node_root())).unwrap();
    net.run();
    for (db, acc, v) in [(&ann, &aa, "by Ann"), (&ben, &ab, "by Ben")] {
        net.advance(1_000);
        write(db, doc, v);
        net.run();
        assert_eq!(reads(&out.db, doc).as_deref(), Some(v));
        let s = crate::last(&out.db, doc);
        assert_eq!((s.author, s.behind), (team.actor(), vec![]));
        for x in [&ann, &ben] {
            let s = crate::last(x, doc);
            assert_eq!((s.author, s.behind.first()), (team.actor(), Some(&acc.actor())), "the team's people know who");
        }
    }
    let names = [node(&ann, "Ann"), node(&ben, "Ben"), vec![tid("Ann's account", aa.thing()), actor("Ann", aa.actor()), tid("Ben's account", ab.thing()), actor("Ben", ab.actor()), tid("the team's thing", team.thing())]].concat();
    assert_eq!(found(&names, &out, 2, &frames), Vec::<String>::new());
    // Ann sees nobody behind Ben, nor he behind her
    let ann_sees = crate::last(&ann, doc).behind;
    assert_eq!(ann_sees, [ab.actor()], "one step");
    let bn = ben.node_root();
    net.expect(move |n, k| n == bn && matches!(k, N::LostAccess(_) | N::OwnWriteInvalid(_) | N::Refused(_)));
    net.advance(1_000);
    net.set_online(1, false);
    ann.set_role(team.thing(), ben_is, None, RoleOpts::default()).unwrap();
    write(&ben, doc, "late");
    write(&ann, doc, "after");
    net.run();
    net.set_online(1, true);
    net.run();
    assert_eq!((reads(&ann, doc).as_deref(), reads(&out.db, doc).as_deref()), (Some("after"), Some("after")));
    assert_ne!(reads(&ben, doc).as_deref(), Some("after"));
}

// One node acts for two people. A peer that shares a thing with each meets each apart: no frame it is sent names both.
#[test]
fn two_accounts_on_one_node_are_met_apart() {
    let c = clock();
    let net = ManualNet::new(c.clone());
    let frames = listened(&net);
    let (db, first, _) = person(&net, 1, &c);
    // the second is made elsewhere and this node paired into it, as a person's node acts for one by its settings alone
    let (other, second, _) = person(&net, 2, &c);
    let door = make(&other, &second, "door");
    drive(&net, db.redeem(&other.make_link(door, Role::Read, second.home(), Default::default()).unwrap(), db.node_root())).unwrap();
    other.set_role(second.thing(), db.node_actor(), crate::full(Role::Admin), Default::default()).unwrap();
    drive(&net, db.redeem(&other.locator(second.thing()).unwrap(), db.node_root())).unwrap();
    net.run();
    let second_here = Realm::of(&db, second.thing()).unwrap().unwrap();
    assert_eq!(second_here, second.realm());
    let peer = stranger(&net, 3, &c);
    net.set_online(1, false);
    let mut things = Vec::new();
    for (r, name) in [(first.realm(), "of the first"), (second_here, "of the second")] {
        let mut w = db.write();
        let t = w.create(r.actor(), None).unwrap();
        w.at(r.home(), osis::core::HOLDS).add(&osis::Strong(t)).unwrap();
        w.at(t, NAME).set(&name.to_string()).unwrap();
        w.commit().unwrap();
        let link = db.make_link(t, Role::Read, r.home(), Default::default()).unwrap();
        drive(&net, peer.db.redeem(&link, peer.db.node_root())).unwrap();
        net.run();
        things.push(t);
        assert_eq!(reads(&peer.db, t).as_deref(), Some(name));
    }
    for (t, v) in things.iter().zip(["one more", "two more"]) {
        write(&db, *t, v);
        net.run();
        assert_eq!(reads(&peer.db, *t).as_deref(), Some(v));
    }
    let [a, b] = [first.actor(), second.actor()].map(|t| t.as_bytes().to_vec());
    let has = |f: &[u8], n: &[u8]| f.windows(n.len()).any(|w| w == n);
    let sent = frames.lock().unwrap();
    let to: Vec<_> = sent.iter().filter(|f| f.1 == 2).collect();
    assert!(to.iter().any(|f| has(&f.2, &a)) && to.iter().any(|f| has(&f.2, &b)));
    assert!(!to.iter().any(|f| has(&f.2, &a) && has(&f.2, &b)), "a frame names both");
    drop(sent);
    let names = [node(&db, "the node"), vec![tid("the first account", first.thing()), tid("the second account", second.thing())]].concat();
    assert_eq!(found(&names, &peer, 2, &frames), Vec::<String>::new());
}

