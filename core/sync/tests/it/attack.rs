//! What a hostile outsider, contact or store learns through the product's own steps (spec/sync-opens.md Properties, What a stranger
//! learns; notes/studies/actor-keys.md, What is wanted 1). Nodes 0 and 1 are of the account A, whose actor is F; node 2 is a contact
//! that writes T with F.

use crate::harness::*;
use osis_base::{Role, Tid};
use std::collections::{BTreeMap, BTreeSet, HashSet};

fn story() -> (World, Tid) {
    let mut w = World::new(0);
    w.record = true;
    w.net.said = Some(Default::default());
    w.add_node();
    w.run();
    w.pair(0);
    w.run();
    let o = w.add_node();
    let l = w.make_link(0, w.node(0).account.unwrap().profile, Role::Read);
    w.redeem(o, &l);
    w.run();
    let t = make(&mut w, 0);
    let actor = w.node(o).account.unwrap().actor;
    w.told(0, t, actor, &grant(Role::Write)).unwrap();
    w.run();
    (w, t)
}

type Frames = BTreeMap<(usize, usize, &'static str), (u64, u64)>;

/// What nodes 0 and 1 send node 2 once it wants `x`, which it was never shown: how many frames of each kind, and of how many bytes.
fn asked(w: &mut World, x: Tid) -> Frames {
    let before = w.net.frames.clone();
    let mut w = w.copy();
    hold(&mut w, 2, x);
    w.run();
    w.advance(60_000);
    w.run();
    let had = |k| before.get(k).copied().unwrap_or_default();
    w.net.frames.iter().filter(|(k, _)| k.1 == 2).map(|(k, v)| (*k, (v.0 - had(k).0, v.1 - had(k).1))).filter(|x| x.1.0 > 0).collect()
}

// spec/sync-opens.md Properties: of a thing it has no role on a contact learns what a node not holding it would answer: the account's own
// thing, its home, a node root, a thing kept to itself; each beside a tid that nobody has
#[test]
fn asking_for_what_is_refused_tells_nothing() {
    let (mut w, _) = story();
    let own = make(&mut w, 0);
    w.run();
    let a = w.node(0).account.unwrap();
    let root = w.engine(1).root();
    let none = asked(&mut w, Tid::from_bytes([0x5a; 24]));
    assert!(!none.is_empty(), "control: it is answered something");
    assert_eq!(asked(&mut w, Tid::from_bytes([0xa5; 24])), none, "control: two that nobody has");
    let mut out = vec![];
    for (name, x) in [("the account's thing", a.thing), ("its home", a.home), ("a node root", root), ("a thing of its own", own)] {
        let got = asked(&mut w, x);
        if got != none {
            out.push((name, got));
        }
    }
    assert!(out.is_empty(), "where nobody has it: {none:?}\nelse: {out:#?}");
}

// What is wanted 1, at a store: node 2 keeps the account's thing A in a blind store and T, on which F has a role. Nothing it holds or was
// sent has the two together, and by the key units it holds F is no more A's than any other
#[test]
fn a_store_of_an_account_does_not_learn_its_actor() {
    let (mut w, _) = story();
    let a = w.node(0).account.unwrap();
    let store = w.node(2).account.unwrap().actor;
    w.told(0, a.thing, store, &grant(Role::Sync)).unwrap();
    hold(&mut w, 2, a.thing);
    w.run();
    w.advance(60_000);
    w.run();
    assert_eq!(w.store(2).holding(&osis_blob::Unit::Kept(a.thing)), Some(osis_engine::sync::Holding::Kept), "control");
    let has = |p: &[u8], id: &[u8]| p.windows(id.len()).any(|x| x == id);
    // (its own index keeps many facts a row: what was brought is in the commits, the records and the blobs)
    let mut all: Vec<(String, Vec<u8>)> = w.forensic(2).into_iter().filter(|r| !matches!(r.from, osis_store::Source::Row(_) | osis_store::Source::RawRow(_))).map(|r| (format!("{:?}", r.from), r.plain)).collect();
    let e = w.engine(2);
    for c in e.commit_ids() {
        let says = format!("{:?}", e.header(&c).map(|h| (h.kind, h.author())));
        all.push((says, e.package(&c).unwrap().unwrap().bytes));
    }
    all.extend(e.actor_records().into_iter().map(|r| (format!("{r:?}"), e.record(&r).unwrap().unwrap().encode())).collect::<Vec<_>>());
    let [on_a, by_f] = [a.thing.as_bytes(), &a.actor.as_bytes()[..]].map(|id| all.iter().filter(|x| has(&x.1, id)).map(|x| &x.0).collect::<BTreeSet<_>>());
    assert!(!on_a.is_empty() && !by_f.is_empty(), "control");
    let both: Vec<_> = on_a.intersection(&by_f).collect();
    assert!(both.is_empty(), "A {:?}, F {:?}, what names both: {both:#?}", a.thing, a.actor);
}

// What is wanted 1, spec/sync-opens.md Properties (no message says that two of a node's actors are one node's): node 0 acts as F and, by a
// second thing M, as G. Node 2 shares T with F and U with G, node 3 shares U with G alone. All that node 0 says on the connections it
// shows F on is set beside all it says on those it shows G on
#[test]
fn two_connections_of_one_node_have_nothing_in_common() {
    let (mut w, t) = story();
    let m = make(&mut w, 0);
    let g = actor_of(&mut w, 0, m);
    let f = w.node(0).account.unwrap().actor;
    let o = w.node(2).account.unwrap().actor;
    let u = w.write(0, |e| {
        let mut b = osis_engine::Mutation::new();
        let u = b.create(e.thing_record(g, None));
        let me = e.root();
        b.op(me, &osis_schema::core_types::HOLDS, osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(osis_base::Value::Strong(u)) }).unwrap();
        e.commit(b).unwrap();
        u
    });
    w.told(0, u, o, &grant(Role::Write)).unwrap();
    hold(&mut w, 2, u);
    w.run();
    w.set_value(0, t, "as F");
    w.set_value(0, u, "as G");
    w.run();
    w.advance(120_000);
    w.run();
    let has = |p: &[u8], x: &osis_base::ActorId| p.windows(32).any(|b| b == x.as_bytes());
    let on: Vec<(osis_sync::ConnId, Vec<u8>)> = w.net.said_on.iter().filter(|(k, _)| k.0 == 2).map(|(k, v)| (k.1, v.clone())).collect();
    let each: Vec<_> = on.iter().map(|(c, p)| (c.0, p.len(), has(p, &f), has(p, &g))).collect();
    assert!(each.iter().any(|x| x.2) && each.iter().any(|x| x.3), "control: {each:?}");
    assert!(!each.iter().any(|x| x.2 && x.3), "one connection names both: {each:?}");
    // every ID, key, nonce and seal is a run of 16 bytes that vary; framing and stamps are none
    // (node 2's own actor is named on both, its peer on each: where it stands beside framing is no news)
    let name = osis_blob::Unit::Keys(o).name().0;
    let of = |p: &[u8]| {
        let mut p = p.to_vec();
        while let Some(at) = p.windows(name.len()).position(|x| x == name) {
            p[at..at + name.len()].fill(0);
        }
        p.windows(16).filter(|b| b.iter().collect::<BTreeSet<_>>().len() >= 14).map(<[u8]>::to_vec).collect::<HashSet<_>>()
    };
    let said = |name: &osis_base::ActorId| on.iter().filter(|(_, p)| has(p, name)).map(|(_, p)| of(p)).collect::<Vec<_>>();
    // (what node 2 said itself comes back to it)
    let own: HashSet<Vec<u8>> = w.net.said_on.iter().filter(|(k, _)| k.2 == 2).flat_map(|(_, p)| of(p)).collect();
    let both = |a: &HashSet<Vec<u8>>, b: &HashSet<Vec<u8>>| a.intersection(b).filter(|x| !own.contains(*x)).map(|x| x.iter().map(|b| format!("{b:02x}")).collect::<String>()).collect::<Vec<_>>();
    let (as_f, as_g) = (said(&f), said(&g));
    assert!(as_f.windows(2).any(|x| !both(&x[0], &x[1]).is_empty()), "control: two that show F");
    for (a, b) in as_f.iter().flat_map(|a| as_g.iter().map(move |b| (a, b))) {
        assert!(both(a, b).is_empty(), "said on both: {:?}", both(a, b));
    }
}
