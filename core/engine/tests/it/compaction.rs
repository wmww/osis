//! When a node compacts of its own accord, and what goes with the bodies a snapshot or a purge drops
//! (spec/sync-compaction.md §1): the pieces nothing links any more, and no other.

use crate::common::*;
use crate::covered::drop_all_covered;
use osis_base::{BlobId, Role, Strong, Tid, Value};
use osis_crypto::{Rng, SeededRng};
use osis_engine::Mutation;
use osis_schema::Aspect;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

const FILE: Aspect<Value> = Aspect::new("t:blob.0", &TEST);

/// Node 0 made `t`; node 1 has `role` on it.
fn two(role: Role) -> (Vec<Peer>, Tid) {
    let mut nodes = Nodes::new(2, 13).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let t = thing(&mut nodes[0], who[0]);
    nodes[0].engine.grant(&t, who[1], &grant(role)).unwrap();
    nodes[1].engine.hold(Strong(t)).unwrap();
    hand(&mut nodes, t);
    (nodes, t)
}

fn thing(p: &mut Peer, me: osis_base::ActorId) -> Tid {
    let mut m = Mutation::new();
    let t = p.engine.new_thing(&mut m, me);
    p.commit(m).unwrap();
    t
}

/// Node 1 hears what node 0 wrote of `t`.
fn hand(nodes: &mut [Peer], t: Tid) {
    let has: BTreeSet<_> = nodes[1].engine.commit_ids().into_iter().collect();
    let mut ids: Vec<_> = nodes[0].engine.commit_ids().into_iter().filter(|c| !has.contains(c)).map(|c| (nodes[0].engine.header(&c).unwrap(), c)).filter(|(h, _)| h.aspects.iter().any(|a| a.tid == t)).map(|(h, c)| (h.kind != osis_commit::Kind::Role, h.ts, c)).collect();
    ids.sort();
    for (.., c) in ids {
        let pk = nodes[0].engine.package(&c).unwrap().unwrap();
        nodes[1].receive(&pk).unwrap();
    }
    nodes[1].engine.passes_in_flight(&BTreeSet::new()).unwrap();
}

fn set(p: &mut Peer, t: Tid, k: &Aspect<Value>, v: &Value) -> osis_base::CommitId {
    p.clock.advance(1_000);
    let mut m = Mutation::new();
    m.set(t, k, v).unwrap();
    p.commit(m).unwrap().unwrap()
}

fn add(p: &mut Peer, t: Tid, i: usize) {
    p.clock.advance(1_000);
    let mut m = Mutation::new();
    m.op(t, &BIG, osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s(&format!("k{i:03}")))], op: osis_crdt::Op::Set(s("a value")) }).unwrap();
    p.commit(m).unwrap();
}

/// Compacts what `p` finds due and drops what that covers: the snapshots it wrote of the maps.
fn compact(p: &mut Peer) -> usize {
    let n = p.engine.compactions().unwrap().iter().filter(|x| x.1 == BIG.name()).count();
    drop_all_covered(&mut p.engine).unwrap();
    n
}

// §1 trigger: what a replace of a map in pages leaves behind of large values counts as what an edit of one does.
#[test]
fn large_values_replaced_in_pages_pile_up_no_further() {
    let held = [(1, true), (300, true), (300, false)].map(|(n, whole)| {
        let (mut nodes, t) = two(Role::Read);
        let p = &mut nodes[0];
        let most = (0..30u8).map(|i| {
            p.clock.advance(1_000);
            let small = (0..n).map(|k| (s(&format!("k{k:03}")), s("a value")));
            let large = Value::Bytes(vec![i; 300_000]);
            let op = match whole || i == 0 {
                true => osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Replace(Value::Map(small.chain([(s("large"), large)]).collect())) },
                false => osis_crdt::PathOp { path: vec![osis_crdt::PathSeg::Key(s("large"))], op: osis_crdt::Op::Set(large) },
            };
            let mut m = Mutation::new();
            m.op(t, &BIG, op).unwrap();
            p.commit(m).unwrap();
            compact(p);
            p.engine.held_bodies(&t, &BIG.name())
        });
        most.max().unwrap()
    });
    assert_eq!(held, [held[0]; 3], "in a row, in pages, and replaced alone there");
}

// §1 trigger: what a writer holds of an aspect stays within a few times what it reads, at a few snapshots; a reader
// writes none, nor does a writer while history keeps the bodies. Any of them that comes to count starts it, with no
// write: the role, or a setting.
#[test]
fn a_writer_compacts_what_piles_up() {
    let (mut nodes, t) = two(Role::Read);
    let mut snaps = 0;
    for i in 0..60 {
        add(&mut nodes[0], t, i);
        let mut quiet = nodes[0].copy().unwrap();
        snaps += compact(&mut nodes[0]);
        assert_eq!(compact(&mut nodes[0]), 0, "once");
        assert!(nodes[0].engine.held_bodies(&t, &BIG.name()) <= 40, "{i}");
        if i == 30 {
            // partway through an input it writes nothing
            quiet.engine.begin_batch();
            (0..60).for_each(|i| add(&mut quiet, t, 100 + i));
            assert_eq!(quiet.engine.compactions().unwrap(), []);
            quiet.engine.end_batch().unwrap();
            assert!(compact(&mut quiet) > 0);
        }
    }
    assert!((2..=20).contains(&snaps), "{snaps}");
    let want = nodes[0].engine.get(&t, &BIG.name()).unwrap();
    nodes[0].restart(1).unwrap();
    assert_eq!(nodes[0].engine.get(&t, &BIG.name()).unwrap(), want);
    // a reader, of writes no snapshot covers
    let [me, who] = [0, 1].map(|i| nodes[i].engine.node_actor());
    let u = thing(&mut nodes[0], me);
    nodes[0].engine.grant(&u, who, &grant(Role::Read)).unwrap();
    nodes[1].engine.hold(Strong(u)).unwrap();
    (0..60).for_each(|i| add(&mut nodes[0], u, i));
    hand(&mut nodes, u);
    assert_eq!(compact(&mut nodes[1]), 0);
    nodes[0].engine.grant(&u, who, &grant(Role::Write)).unwrap();
    hand(&mut nodes, u);
    assert_eq!(compact(&mut nodes[1]), 1, "once it may write");
    let keeps = |p: &mut Peer, history| {
        let mut m = Mutation::new();
        m.set(u, &ct::RETENTION, &ct::RetentionSetting { default: Some(ct::RetentionEntry { history, ..Default::default() }), ..Default::default() }).unwrap();
        p.clock.advance(1_000);
        p.commit(m).unwrap();
    };
    compact(&mut nodes[0]);
    keeps(&mut nodes[0], Some(osis_schema::History::Forever));
    (60..120).for_each(|i| add(&mut nodes[0], u, i));
    assert_eq!(compact(&mut nodes[0]), 0, "kept by history");
    keeps(&mut nodes[0], None);
    assert!(compact(&mut nodes[0]) > 0, "once none keeps them");
}

fn bytes(seed: u64) -> Vec<u8> {
    let mut b = vec![0u8; 1 << 20];
    SeededRng::from_u64(seed).fill_bytes(&mut b);
    b
}

fn file(p: &mut Peer, t: Tid) -> Option<Value> {
    p.engine.get_full(&t, &FILE.name()).unwrap()
}

fn trees(p: &mut Peer, t: Tid) -> BTreeSet<BlobId> {
    p.engine.live_trees(&t).unwrap().blobs
}

fn freed(p: &mut Peer) -> BTreeSet<BlobId> {
    p.engine.freed_rows().into_iter().map(|x| x.0).collect()
}

// §1 Freed links: a value edited and compacted frees the pieces the edit replaced, and none it still links: their
// bytes go, and they are named for peers to delete, over an open, until told done; a value that links one again takes
// it back.
#[test]
fn the_pieces_an_edit_replaced_go() {
    let (mut nodes, t) = two(Role::Read);
    let p = &mut nodes[0];
    set(p, t, &FILE, &Value::Bytes(bytes(1)));
    let first = trees(p, t);
    let mut now = bytes(1);
    now[500_000] ^= 1;
    set(p, t, &FILE, &Value::Bytes(now.clone()));
    let second = trees(p, t);
    assert_eq!(freed(p), BTreeSet::new(), "while the first is held");
    p.engine.snapshot(&t, &FILE.name()).unwrap().unwrap();
    drop_all_covered(&mut p.engine).unwrap();
    let gone: BTreeSet<BlobId> = first.difference(&second).copied().collect();
    assert!(!gone.is_empty() && gone.len() < first.len());
    for opened in [false, true] {
        if opened {
            p.restart(1).unwrap();
        }
        assert_eq!(freed(p), gone, "opened {opened}");
        assert!(gone.iter().all(|b| !p.engine.holds_blob(b).unwrap()));
        assert_eq!(file(p, t), Some(Value::Bytes(now.clone())));
        assert!(second.iter().all(|b| p.engine.holds_blob(b).unwrap()));
    }
    // purged, all of it goes
    let mut m = Mutation::new();
    m.purge(osis_commit::PurgeItem::Aspect { tid: t, ak: FILE.name() });
    p.clock.advance(1_000);
    p.commit(m).unwrap();
    assert_eq!(freed(p), first.union(&second).copied().collect());
    assert!(second.iter().all(|b| !p.engine.holds_blob(b).unwrap()));
}

// §1 Freed links: a link that opens nothing keeps no piece from going by another to the same blob, whichever body held it.
#[test]
fn a_false_link_beside_a_true_one_keeps_no_piece() {
    let (mut nodes, t) = two(Role::Read);
    let p = &mut nodes[0];
    let any = ak("x:file.0");
    let set = |p: &mut Peer, v: &Value| {
        p.clock.advance(1_000);
        let mut m = Mutation::new();
        m.set(t, &any, v).unwrap();
        p.commit(m).unwrap().unwrap()
    };
    let first = set(p, &Value::Bytes(bytes(1)));
    let all = trees(p, t);
    let Some(Value::Link(l)) = p.engine.get(&t, &any).unwrap() else { panic!("a link") };
    let lies = |k: u8| Value::link(osis_base::Link { key: [k; 32], ..*l });
    let second = set(p, &Value::List(vec![lies(0), Value::Link(l.clone()), lies(255)]));
    let third = set(p, &Value::List(vec![lies(1)]));
    // the one that holds both last
    for c in [first, third, second] {
        assert_eq!(freed(p), BTreeSet::new());
        assert!(all.iter().all(|b| p.engine.holds_blob(b).unwrap()));
        p.clock.advance(1_000);
        let mut m = Mutation::new();
        m.purge_commit(c, t, any.clone());
        p.commit(m).unwrap();
    }
    assert_eq!(freed(p), all);
    assert!(all.iter().all(|b| !p.engine.holds_blob(b).unwrap()));
}

// §1 Freed links, spec/crypto.md §5 piece salt: a thing's links free that thing's pieces alone: whoever links another
// thing's value there, as it is or forged to pass for this thing's, has nothing of it freed here, nor at peers.
#[test]
fn a_link_to_another_things_piece_frees_nothing() {
    for forged in [false, true] {
        let (mut nodes, t) = two(Role::Read);
        let me = nodes[0].engine.node_actor();
        let p = &mut nodes[0];
        let u = thing(p, me);
        set(p, t, &FILE, &Value::Bytes(bytes(1)));
        let mine = trees(p, t);
        let Some(Value::Link(mut l)) = p.engine.get(&t, &FILE.name()).unwrap() else { panic!("a link") };
        if forged {
            let dedup = osis_crypto::dedup_secret(&p.engine.get_typed(&u, &ct::CREATED).unwrap().unwrap().nonce);
            let (_, plain) = osis_blob::open(&p.engine.blob(&l.blob).unwrap().unwrap(), &osis_crypto::Secret32::from_bytes(l.key)).unwrap();
            let (level, kids) = osis_blob::tree::parse_node(&plain).unwrap();
            (l.hash, l.salt) = (osis_blob::tree::node_hash(&dedup, level, &kids), osis_crypto::piece_salt(&dedup, &l.key));
        }
        let other = ak("x:file.0");
        for v in [Value::Link(l), Value::Int(1)] {
            p.clock.advance(1_000);
            let mut m = Mutation::new();
            m.set(u, &other, &v).unwrap();
            p.commit(m).unwrap();
        }
        p.engine.snapshot(&u, &other).unwrap().unwrap();
        drop_all_covered(&mut p.engine).unwrap();
        assert_eq!(p.engine.held_bodies(&u, &other), 1, "the snapshot alone");
        assert_eq!(freed(p), BTreeSet::new(), "forged {forged}");
        assert!(mine.iter().all(|b| p.engine.holds_blob(b).unwrap()));
        assert_eq!(file(p, t), Some(Value::Bytes(bytes(1))));
    }
}

// spec/history.md §3 Settings kept: a setting replaced and compacted stays while a write may be in history by it, though
// it has no history itself, so who comes later lists what those before do; it goes once none may.
#[test]
fn a_setting_is_kept_while_something_may_be_in_history_by_it() {
    use osis_engine::engine::listing::CommitFrom;
    use osis_schema::History;
    const DAY: u64 = 86_400_000;
    let (mut nodes, t) = two(Role::Read);
    let keeps = |p: &mut Peer, days: Option<u64>| {
        let mut m = Mutation::new();
        let all = days.map_or_else(Default::default, |d| ct::RetentionSetting::of(REG.name(), ct::RetentionEntry { history: Some(History::AfterReplaced(d * DAY)), ..Default::default() }));
        m.set(t, &ct::RETENTION, &all).unwrap();
        p.clock.advance(1_000);
        p.commit(m).unwrap();
        p.engine.snapshot(&t, &ct::RETENTION.name()).unwrap();
        drop_all_covered(&mut p.engine).unwrap();
    };
    let lists = |p: &mut Peer| -> Vec<osis_base::CommitId> {
        let on = p.engine.places(&[(t, REG.name())], CommitFrom::Oldest, 9);
        on.iter().filter(|x| p.engine.commit_row(&x.id, &|_| true, usize::MAX).unwrap().is_some_and(|r| !r.parts.is_empty())).map(|x| x.id).collect()
    };
    let p = &mut nodes[0];
    keeps(p, Some(2));
    let one = set(p, t, &REG, &s("one"));
    let two = set(p, t, &REG, &s("two"));
    keeps(p, Some(3));
    nodes.iter_mut().for_each(|p| { p.clock.advance(DAY); p.tick().unwrap(); });
    drop_all_covered(&mut nodes[0].engine).unwrap();
    hand(&mut nodes, t);
    for (i, p) in nodes.iter_mut().enumerate() {
        assert_eq!(lists(p), [one, two], "node {i}");
    }
    let held = |p: &Peer| p.engine.held_bodies(&t, &ct::RETENTION.name());
    let p = &mut nodes[0];
    keeps(p, None);
    set(p, t, &REG, &s("three"));
    p.engine.snapshot(&t, &REG.name()).unwrap();
    // oldest first, one a pass
    while !drop_all_covered(&mut p.engine).unwrap().is_empty() {}
    assert_eq!(held(p), 1, "the last, in a snapshot");
    assert_eq!(lists(p), []);
}

// promise: deleted-stays-deleted
// spec/crypto.md, Deleted stays deleted: a commit or thing that no row of this node names any more is named by no earlier
// version of one either, whichever row outlived it: an index keeps one row of all that is held of a thing, and the node one of
// every thing it trusts.
#[test]
fn what_is_forgotten_is_named_in_no_earlier_row() {
    use osis_store::Source;
    let cfg = osis_store::StoreConfig { arity: 2, page_max: 512, ..Default::default() };
    let p = &mut Nodes::with(1, 13, cfg).peers[0];
    p.backend.record_history();
    let me = p.engine.node_actor();
    let t = thing(p, me);
    let root = p.engine.root();
    let (mut commits, mut things) = (BTreeSet::new(), BTreeSet::new());
    for round in 0..4 {
        let entry = ct::RetentionEntry { history: Some(osis_schema::History::AfterReplaced(1 + round)), ..Default::default() };
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::of(REG.name(), entry)).unwrap();
        p.clock.advance(1_000);
        p.commit(m).unwrap();
        (0..3).for_each(|i| _ = set(p, t, &REG, &s(&format!("value {round} {i}"))));
        (0..3).for_each(|i| add(p, t, i));
        let x = thing(p, me);
        p.engine.hold(Strong(x)).unwrap();
        p.engine.unhold(Strong(x)).unwrap();
        let left = p.engine.left_closure();
        p.engine.released(&left).unwrap();
        things.insert(x);
        commits.extend(p.engine.commit_ids());
        for (t, k) in [(t, ct::RETENTION.name()), (t, REG.name()), (t, BIG.name()), (root, ct::HOLDS.name())] {
            p.engine.snapshot(&t, &k).unwrap();
        }
        commits.extend(p.engine.commit_ids());
        p.clock.advance(1_000);
        p.tick().unwrap();
        while !drop_all_covered(&mut p.engine).unwrap().is_empty() {}
        let spent: Vec<_> = p.engine.commit_ids().into_iter().filter(|c| p.engine.forgettable(c).unwrap()).collect();
        p.engine.forget_commits(&spent).unwrap();
    }
    let live: BTreeSet<Vec<u8>> = p.backend.dump().into_iter().map(|(k, _)| k).collect();
    let rows = p.engine.forensic(&p.backend).unwrap().into_iter().filter_map(|r| match r.from {
        Source::Row(k) => Some((live.contains(&k), r.plain)),
        _ => None,
    });
    let (now, before): (Vec<_>, Vec<_>) = rows.partition(|r| r.0);
    let named = |rows: &[(bool, Vec<u8>)], id: &[u8]| rows.iter().any(|r| contains(&r.1, id));
    for (ids, least) in [(commits.iter().map(|c| c.0.to_vec()).collect::<Vec<_>>(), 10), (things.iter().map(|t| t.as_bytes().to_vec()).collect(), 2)] {
        let gone: Vec<_> = ids.iter().filter(|c| !named(&now, c)).collect();
        assert!(gone.len() > least, "control: {} of {} went", gone.len(), ids.len());
        let left: Vec<_> = gone.into_iter().filter(|c| named(&before, c)).map(|c| osis_base::hex::encode(c)).collect();
        assert!(left.is_empty(), "named in earlier rows: {left:?}");
    }
}
