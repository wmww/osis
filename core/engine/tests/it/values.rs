//! What one node writes and reads of every kind of value, small and held in pages, loaded or not.

use crate::common::*;
use osis_base::{RefKind, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::{Rng, SeededRng};
use osis_engine::Mutation;
use osis_engine::engine::listing::{CommitFrom, CommitPos, PartBody};
use osis_schema::core_types as ct;

/// A node and a thing of its own, its history kept.
fn one() -> (Peer, Tid) {
    let mut p = Nodes::new(1, 6).peers.remove(0);
    let me = p.engine.node_actor();
    let mut m = Mutation::new();
    let t = p.engine.new_thing(&mut m, me);
    let entry = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    m.set(t, &ct::RETENTION, &ct::RetentionSetting { default: Some(entry), ..Default::default() }).unwrap();
    p.commit(m).unwrap();
    (p, t)
}

/// `op` at `path` of `(t, a)`: whether it wrote.
fn write(p: &mut Peer, t: Tid, a: &str, path: Vec<PathSeg>, op: Op) -> Option<osis_base::CommitId> {
    let mut m = Mutation::new();
    match [&TEXT, &LIST].into_iter().find(|k| k.name() == ak(a)) {
        Some(k) => m.op(t, k, PathOp { path, op }).unwrap(),
        None => m.op(t, &ak(a), PathOp { path, op }).unwrap(),
    };
    p.clock.advance(1_000);
    p.commit(m).unwrap()
}

// spec/crdt.md §5.7, §6, §8: inserts, deletes, moves, edits and undos by index do to a text and a list what they
// do to a plain one, held in one row or in pages, the node opened again or holding nothing of it loaded.
#[test]
fn a_text_edited_by_index_is_as_a_plain_one() {
    sequences("t:text.0", true, [40, 2_500]);
}

#[test]
fn a_list_edited_by_index_is_as_a_plain_one() {
    sequences("t:list.0", false, [12, 150]);
}

fn sequences(a: &str, text: bool, sizes: [usize; 2]) {
    for n in sizes {
        let (mut p, t) = one();
        let mut rng = SeededRng::from_u64(0);
        let mut pick = |n: usize| (rng.next_u64() % n.max(1) as u64) as usize;
        let mut made = 0;
        let mut fresh = |k: usize, pick: &mut dyn FnMut(usize) -> usize| -> Vec<String> {
            (0..k).map(|_| { made += 1; if text { char::from(b'a' + pick(26) as u8).to_string() } else { format!("item {made}") } }).collect()
        };
        let items = |v: &[String]| if text { vec![s(&v.concat())] } else { v.iter().map(|x| s(x)).collect() };
        let whole = |v: &[String]| if text { s(&v.concat()) } else { Value::List(v.iter().map(|x| s(x)).collect()) };
        let mut want = fresh(n, &mut pick);
        write(&mut p, t, a, vec![], Op::Insert { at: 0, items: items(&want) }).unwrap();
        for step in 0..18 {
            match step % 4 {
                0 => p.restart(step).unwrap(),
                _ => p.engine.forget_cached(&t, &ak(a)),
            }
            let before = want.clone();
            let (at, len) = (pick(want.len()), 1 + pick(5).min(want.len() - 1));
            let at = at.min(want.len() - len);
            let op = match step % 6 {
                0 | 1 => {
                    let new = fresh(len, &mut pick);
                    want.splice(at..at, new.iter().cloned());
                    Op::Insert { at, items: items(&new) }
                }
                2 => {
                    want.drain(at..at + len);
                    Op::Delete { at, len }
                }
                3 => {
                    let moved: Vec<String> = want.drain(at..at + len).collect();
                    let to = pick(want.len());
                    want.splice(to..to, moved);
                    Op::Move { at, len, to }
                }
                4 => {
                    let new = fresh(2, &mut pick);
                    want.splice(at..at + len, new);
                    Op::Edit { base: whole(&before), new: whole(&want) }
                }
                _ => {
                    want.drain(at..at + len);
                    Op::Delete { at, len }
                }
            };
            if let Some(c) = write(&mut p, t, a, vec![], op.clone())
                && step % 6 == 5
            {
                p.engine.revert(&c).unwrap().unwrap();
                want = before;
            }
            let at = pick(want.len());
            let end = (at + 7).min(want.len());
            assert_eq!(p.engine.get_range(&t, &ak(a), &[], at..end).unwrap(), Some(whole(&want[at..end])), "{a} of {n}, step {step}: {op:?}");
            assert_eq!(p.engine.get(&t, &ak(a)).unwrap(), Some(whole(&want)), "{a} of {n}, step {step}: {op:?}");
        }
    }
}

// spec/crdt.md §5.6, §8: what is put, replaced, taken out and undone by key does to a map what it does to
// a plain one, in one row or in pages, opened again or not loaded.
#[test]
fn a_map_edited_by_key_is_as_a_plain_one() {
    for n in [12, 400] {
        let (mut p, t) = one();
        let mut rng = SeededRng::from_u64(1);
        let mut pick = |n: usize| (rng.next_u64() % n.max(1) as u64) as usize;
        let of = |i: usize, g: usize| (s(&format!("k{i:04}")), s(&format!("{i} of {g} {}", "x".repeat(180))));
        let mut want: osis_base::ValueMap = (0..n).map(|i| of(i, 0)).collect();
        write(&mut p, t, "t:big.0", vec![], Op::Set(Value::Map(want.clone())));
        for step in 1..=24 {
            if step % 4 == 0 { p.restart(step as u64).unwrap() } else { p.engine.forget_cached(&t, &BIG.name()) }
            let before = want.clone();
            let (k, v) = of(pick(n + 4), step);
            let at = vec![PathSeg::Key(k.clone())];
            let (path, op) = match step % 5 {
                0 | 1 => { want.insert(k, v.clone()); (at, Op::Set(v)) }
                2 => { let k = before.keys().nth(pick(before.len())).unwrap().clone(); want.remove(&k); (vec![], Op::Remove(k)) }
                3 => { want.insert(k, v.clone()); (at, Op::Put(v)) }
                _ => { want.remove(before.keys().next().unwrap()); want.insert(k, v); (vec![], Op::Replace(Value::Map(want.clone()))) }
            };
            let c = write(&mut p, t, "t:big.0", path, op.clone());
            if step % 6 == 0 && let Some(c) = c {
                p.engine.revert(&c).unwrap().unwrap();
                want = before;
            }
            assert_eq!(p.engine.get(&t, &BIG.name()).unwrap(), Some(Value::Map(want.clone())), "{n}, step {step}: {op:?}");
        }
    }
}

/// Two nodes that write a thing.
fn two() -> (Vec<Peer>, Tid) {
    let mut nodes = Nodes::new(2, 6).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let mut m = Mutation::new();
    let t = nodes[0].engine.new_thing(&mut m, who[0]);
    nodes[0].commit(m).unwrap();
    nodes[0].engine.grant(&t, who[1], &grant(osis_base::Role::Write)).unwrap();
    nodes[1].engine.hold(osis_base::Strong(t)).unwrap();
    for x in on(&mut nodes[0], &t) {
        nodes[1].receive(&x).unwrap();
    }
    nodes[1].engine.passes_in_flight(&Default::default()).unwrap();
    (nodes, t)
}

// spec/crdt.md §5.7, §6, §8: a text and a list in pages edited by index at two nodes at once, each holding none of
// it loaded, read alike at both once each has the other's edits, whole and by index.
#[test]
fn two_writers_at_once_in_a_paged_sequence() {
    for (a, n) in [(&TEXT, 2_500), (&LIST, 200)] {
        let (mut nodes, t) = two();
        let (k, mut made) = (a.name(), 0);
        let mut fresh = |n: usize| -> Vec<Value> {
            let of: Vec<String> = (0..n).map(|_| { made += 1; if n > 0 && k == TEXT.name() { char::from(b'a' + (made * 7 % 26) as u8).to_string() } else { format!("item {made:030}") } }).collect();
            if k == TEXT.name() { vec![s(&of.concat())] } else { of.iter().map(|x| s(x)).collect() }
        };
        let mut rng = SeededRng::from_u64(3);
        let mut pick = |n: usize| (rng.next_u64() % n.max(1) as u64) as usize;
        let first = write(&mut nodes[0], t, k.as_str(), vec![], Op::Insert { at: 0, items: fresh(n) }).unwrap();
        let first = nodes[0].engine.package(&first).unwrap().unwrap();
        nodes[1].receive(&first).unwrap();
        for step in 0..12 {
            nodes.iter().for_each(|p| p.clock.advance(1_000));
            let made: Vec<_> = nodes.iter_mut().map(|p| (0..1 + step % 3).map(|_| {
                p.engine.forget_cached(&t, &k);
                let len = match p.engine.get(&t, &k).unwrap() { Some(Value::Str(x)) => x.len(), Some(Value::List(x)) => x.len(), x => panic!("{x:?}") };
                p.engine.forget_cached(&t, &k);
                let (at, most) = (pick(len - 100), if pick(4) == 0 { 90 } else { 4 });
                let op = match pick(3) {
                    0 => Op::Insert { at, items: fresh(1 + pick(most)) },
                    1 => Op::Delete { at, len: 1 + pick(most) },
                    _ => Op::Move { at, len: 1 + pick(4), to: pick(len - 100) },
                };
                let c = write(p, t, k.as_str(), vec![], op);
                c.map(|c| p.engine.package(&c).unwrap().unwrap())
            }).collect::<Vec<_>>()).collect();
            for (i, p) in nodes.iter_mut().enumerate() {
                p.engine.forget_cached(&t, &k);
                made[1 - i].iter().flatten().for_each(|x| _ = p.receive(x).unwrap());
            }
            let whole = nodes[0].engine.get(&t, &k).unwrap().unwrap();
            assert_eq!(nodes[1].engine.get(&t, &k).unwrap().as_ref(), Some(&whole), "{k:?}, step {step}");
            for p in &mut nodes {
                p.engine.forget_cached(&t, &k);
                let at = pick(1_000).min(90);
                let want = match &whole { Value::Str(x) => s(&x[at..at + 40]), Value::List(x) => Value::List(x[at..at + 40].to_vec()), _ => panic!() };
                assert_eq!(p.engine.get_range(&t, &k, &[], at..at + 40).unwrap(), Some(want), "{k:?}, step {step}");
            }
        }
        nodes.iter_mut().for_each(|p| p.engine.check_index());
    }
}

// spec/crdt.md §5: what two writers who had not heard each other make of each kind of value, at both, whichever came
// first.
#[test]
fn two_writers_at_once_on_every_kind_of_value() {
    let (mut nodes, t) = two();
    let int = Value::Int;
    let field = |i| vec![PathSeg::Field(i)];
    let at = |k: &str| vec![PathSeg::Key(s(k))];
    let circle = |n| Value::Enum(1, Some(Box::new(Value::Int(n))));
    type Write = (Vec<PathSeg>, Op);
    let rows: Vec<(&str, Option<Write>, Write, Write, Value)> = vec![
        ("t:reg.0", None, (vec![], Op::Set(s("a"))), (vec![], Op::Set(s("b"))), s("b")),
        ("t:count.0", Some((vec![], Op::Inc(int(5)))), (vec![], Op::Inc(int(2))), (vec![], Op::Inc(int(-3))), int(4)),
        ("t:hi.0", None, (vec![], Op::Set(int(9))), (vec![], Op::Set(int(4))), int(9)),
        ("t:lo.0", None, (vec![], Op::Set(int(-9))), (vec![], Op::Set(int(4))), int(-9)),
        ("t:rec.0", Some((vec![], Op::Set(item("old", 1)))), (field(0), Op::Set(s("a"))), (field(1), Op::Set(int(2))), item("a", 2)),
        ("t:shape.0", Some((vec![], Op::Set(circle(1)))), (vec![], Op::Set(circle(2))), (vec![], Op::Set(Value::Enum(0, None))), Value::Enum(0, None)),
        ("t:tags.0", Some((vec![], Op::Add(s("x")))), (vec![], Op::Remove(s("x"))), (vec![], Op::Add(s("y"))), Value::Set([s("y")].into())),
        ("t:map.0", Some((at("k"), Op::Set(item("old", 1)))), ([at("k"), field(0)].concat(), Op::Set(s("a"))), ([at("k"), field(1)].concat(), Op::Set(int(2))), Value::Map([(s("k"), item("a", 2))].into())),
        ("t:list.0", Some((vec![], Op::Insert { at: 0, items: vec![s("x"), s("y")] })), (vec![], Op::Delete { at: 0, len: 1 }), (vec![], Op::Insert { at: 2, items: vec![s("z")] }), Value::List(vec![s("y"), s("z")])),
        ("t:text.0", Some((vec![], Op::Insert { at: 0, items: vec![s("abc")] })), (vec![], Op::Insert { at: 0, items: vec![s("<")] }), (vec![], Op::Insert { at: 3, items: vec![s(">")] }), s("<abc>")),
        ("t:docs.0", Some((at("d"), Op::Set(s("abc")))), (at("d"), Op::Insert { at: 0, items: vec![s("<")] }), (at("d"), Op::Delete { at: 2, len: 1 }), Value::Map([(s("d"), s("<ab"))].into())),
    ];
    let schema = osis_schema::Aspect::<Value>::new;
    for (a, first, zero, one, want) in rows {
        let k = schema(a, &TEST);
        let go = |nodes: &mut Vec<Peer>, i: usize, (path, op): Write| {
            let mut m = Mutation::new();
            m.op(t, &k, PathOp { path, op }).unwrap();
            nodes.iter().for_each(|p| p.clock.advance(1_000));
            let c = nodes[i].commit(m).unwrap().unwrap();
            nodes[i].engine.package(&c).unwrap().unwrap()
        };
        if let Some(w) = first {
            let x = go(&mut nodes, 0, w);
            nodes[1].receive(&x).unwrap();
        }
        let made = [go(&mut nodes, 0, zero), go(&mut nodes, 1, one)];
        nodes[1].receive(&made[0]).unwrap();
        nodes[0].receive(&made[1]).unwrap();
        for p in &mut nodes {
            assert_eq!(p.engine.get(&t, &ak(a)).unwrap().as_ref(), Some(&want), "{a}");
        }
    }
}

// spec/crdt.md §5.5, §5.6; spec/data-model.md §6: a set's members and a map's keys are told apart by value, however
// large: a live one added again writes nothing, one removed goes, in the session that wrote it and the next.
#[test]
fn large_members_and_keys_by_value() {
    let big = |x: u8| Value::Bytes((0..200_000u32).map(|i| (i % 251) as u8 ^ x).collect());
    for rest in [0, 40] {
        let (mut p, t) = one();
        for i in 0..rest {
            write(&mut p, t, "x:set.0", vec![], Op::Add(s(&format!("{i}{}", "f".repeat(200))))).unwrap();
        }
        for x in [1, 2] {
            write(&mut p, t, "x:set.0", vec![], Op::Add(big(x))).unwrap();
        }
        for again in [false, true] {
            if again {
                p.restart(1).unwrap();
            }
            assert!(write(&mut p, t, "x:set.0", vec![], Op::Add(big(2))).is_none(), "held already");
        }
        write(&mut p, t, "x:set.0", vec![], Op::Remove(big(1))).unwrap();
        let Some(Value::Set(v)) = p.engine.get_full(&t, &ak("x:set.0")).unwrap() else { panic!() };
        assert!(v.len() == rest + 1 && v.contains(&big(2)) && !v.contains(&big(1)));
    }
}

// spec/data-model.md §8 What counts: each reference a value reads, once, by its kind; none in what it no longer
// reads: removed, replaced by another shape, or ended.
#[test]
fn what_counts_as_a_reference() {
    let (mut p, t) = one();
    let x = {
        let mut m = Mutation::new();
        let me = p.engine.node_actor();
        let x = p.engine.new_thing(&mut m, me);
        p.commit(m).unwrap();
        x
    };
    let refs = |p: &Peer| {
        let mut out: Vec<(String, RefKind)> = p.engine.references_to(&x).unwrap().into_iter().filter(|r| r.source == t).map(|r| (r.ak.as_str().to_string(), r.kind)).collect();
        out.sort();
        out
    };
    let (strong, weak) = (RefKind::Strong, RefKind::Weak);
    let a = |n: &str| n.to_string();
    write(&mut p, t, "t:refs.0", vec![], Op::Add(Value::Strong(x)));
    write(&mut p, t, "t:refs.0", vec![], Op::Add(Value::Weak(x)));
    assert_eq!(refs(&p), [(a("t:refs.0"), strong), (a("t:refs.0"), weak)]);
    // in a value that is a large one's, at any depth
    let long = Value::List(vec![Value::Bytes(vec![7; 200_000]), Value::List(vec![Value::Weak(x)])]);
    write(&mut p, t, "x:deep.0", vec![], Op::Set(long));
    assert!(refs(&p).contains(&(a("x:deep.0"), weak)));
    write(&mut p, t, "x:deep.0", vec![], Op::Set(Value::Map([(s("k"), Value::Int(1))].into())));
    write(&mut p, t, "t:refs.0", vec![], Op::Remove(Value::Strong(x)));
    assert_eq!(refs(&p), [(a("t:refs.0"), weak)]);
    p.restart(1).unwrap();
    assert_eq!(refs(&p), [(a("t:refs.0"), weak)]);
    let mut m = Mutation::new();
    m.set(t, &ak("x:brief.0"), &Value::Strong(x)).unwrap();
    m.expires(t, &ak("x:brief.0"), osis_base::Time(p.engine.wall().0 + 5_000)).unwrap();
    p.commit(m).unwrap();
    assert_eq!(refs(&p).len(), 2);
    p.clock.advance(6_000);
    p.tick().unwrap();
    assert_eq!(refs(&p), [(a("t:refs.0"), weak)]);
}

// spec/data-model.md §8 What counts: one large member two add at once, each as a tree of its own, holds its references as
// soon as it reads, whichever tree is whole here, in whatever order the two and their blobs come.
#[test]
fn a_large_member_in_two_trees_holds_its_references() {
    let mut nodes = Nodes::new(3, 11).peers;
    let who: Vec<_> = nodes.iter().map(|p| p.engine.node_actor()).collect();
    let mut m = Mutation::new();
    let [t, x] = [0; 2].map(|_| nodes[0].engine.new_thing(&mut m, who[0]));
    nodes[0].commit(m).unwrap();
    for a in &who[1..] {
        nodes[0].engine.grant(&t, *a, &grant(osis_base::Role::Write)).unwrap();
    }
    let packs = on(&mut nodes[0], &t);
    for p in &mut nodes[1..] {
        p.engine.hold(osis_base::Strong(t)).unwrap();
        for pk in &packs {
            p.receive(pk).unwrap();
        }
    }
    let member = Value::List(vec![Value::Strong(x), Value::Bytes(vec![7; 200_000])]);
    let adds = [0, 1].map(|i| {
        let c = write(&mut nodes[i], t, "x:set.0", vec![], Op::Add(member.clone())).unwrap();
        nodes[i].engine.package(&c).unwrap().unwrap()
    });
    for order in [[0, 1], [1, 0]] {
        for whole in [0, 1] {
            for late in [false, true] {
                let mut p = nodes[2].copy().unwrap();
                for i in order {
                    let blobs = if i == whole && !late { adds[i].blobs.clone() } else { Vec::new() };
                    p.receive(&Package { blobs, ..adds[i].clone() }).unwrap();
                }
                if late {
                    p.engine.put_blobs(adds[whole].blobs.clone()).unwrap();
                }
                let reads = p.engine.get_full(&t, &ak("x:set.0")).is_ok_and(|v| v == Some(Value::Set([member.clone()].into())));
                let holds = p.engine.references_to(&x).unwrap().iter().any(|r| r.source == t);
                assert_eq!(holds, reads, "{order:?}, {whole} whole, late {late}");
            }
        }
    }
}

// notes/api.md Commits: pages of commits by time from either end, a bound not counting itself, each body as
// written though replaced since; one past the bytes asked for says so.
#[test]
fn commits_are_read_a_page_at_a_time() {
    let (mut p, t) = one();
    ["a", "b", "c", "d", "e"].iter().for_each(|v| assert!(write(&mut p, t, "t:reg.0", vec![], Op::Set(s(v))).is_some()));
    let on = [(t, ak("t:reg.0"))];
    let page = |p: &mut Peer, from: CommitFrom, n: usize, bytes: usize| -> (Vec<String>, Vec<CommitPos>) {
        let at = p.engine.places(&on, from, n);
        let text = |b: &PartBody| if let PartBody::Held(Some(Value::Str(v))) = b { v.to_string() } else { format!("{b:?}") };
        (at.iter().map(|x| text(&p.engine.commit_row(&x.id, &|_, _| true, bytes).unwrap().unwrap().parts[0].body)).collect(), at)
    };
    let (new, at) = page(&mut p, CommitFrom::Newest, 2, usize::MAX);
    assert_eq!(new, ["e", "d"]);
    assert_eq!(page(&mut p, CommitFrom::Before(at[1]), 2, usize::MAX).0, ["c", "b"]);
    let (old, at) = page(&mut p, CommitFrom::Oldest, 2, usize::MAX);
    assert_eq!(old, ["a", "b"]);
    assert_eq!(page(&mut p, CommitFrom::After(at[1]), 9, usize::MAX).0, ["c", "d", "e"]);
    assert_eq!(page(&mut p, CommitFrom::Newest, 1, 1).0, ["TooLarge"]);
}

// spec/sync-compaction.md §1 Duplicates: of two blobs holding the same of one body the one of the higher ID goes,
// among its kind; a shared one goes beside a unit's own copy, where the body is a copy; a bare header is of either.
#[test]
fn which_of_two_blobs_of_a_body_goes() {
    use osis_engine::sync::Dup;
    let ids = [1, 2].map(|i| osis_base::BlobId([i; 32]));
    let (none, one, two) = ([].into(), [0].into(), [0, 1].into());
    let (open, shut) = ([].into(), [[7; 32]].into());
    let blob = |id: usize, parts, sealed, copy| Dup { id: &ids[id], parts, sealed, copy };
    for (what, a, b, body_copy, goes) in [
        ("the higher of two alike", blob(1, &one, &open, false), blob(0, &one, &open, false), false, true),
        ("the lower", blob(0, &one, &open, false), blob(1, &one, &open, false), false, false),
        ("other parts", blob(1, &one, &open, false), blob(0, &two, &open, false), false, false),
        ("a section not opened", blob(1, &one, &shut, false), blob(0, &one, &open, false), false, false),
        ("a shared one beside a copy of a copy", blob(0, &one, &open, false), blob(1, &one, &open, true), true, true),
        ("a shared one beside a copy", blob(1, &one, &open, false), blob(0, &one, &open, true), false, false),
        ("a copy beside a shared one", blob(1, &one, &open, true), blob(0, &one, &open, false), true, false),
        ("a bare header of another kind", blob(1, &none, &open, true), blob(0, &none, &open, false), false, true),
    ] {
        assert_eq!(a.duplicate_of(&b, body_copy), goes, "{what}");
    }
}

// spec/sync-set.md §2 Not held: each strong of a held thing to one this node is given no role on is named, at once and
// whenever asked, and none to what it holds.
#[test]
fn strongs_to_what_is_not_held_are_named() {
    let mut nodes = Nodes::new(2, 9).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let mut m = Mutation::new();
    let [x, y, z] = [0; 3].map(|_| nodes[0].engine.new_thing(&mut m, who[0]));
    for of in [y, z] {
        m.op(x, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(of)) }).unwrap();
    }
    nodes[0].commit(m).unwrap();
    for t in [x, y] {
        nodes[0].engine.grant(&t, who[1], &grant(osis_base::Role::Read)).unwrap();
    }
    nodes[1].engine.hold(osis_base::Strong(x)).unwrap();
    for t in [x, y] {
        let holds = nodes[0].engine.commit_ids().into_iter().filter(|c| nodes[0].engine.header(c).unwrap().aspects.iter().any(|a| a.tid == t && a.ak.as_str() != "roles.0")).collect::<Vec<_>>();
        for pk in on(&mut nodes[0], &t) {
            nodes[1].receive(&pk).unwrap();
        }
        for c in holds {
            let pk = nodes[0].engine.package(&c).unwrap().unwrap();
            nodes[1].receive(&pk).unwrap();
        }
    }
    let e = &mut nodes[1].engine;
    assert!(e.closure_holds(&y) && !e.closure_holds(&z));
    assert_eq!(e.not_held_from(&x).unwrap(), [z]);
    assert_eq!(e.not_held_among(&x, &[x, y, z].into()).unwrap(), [z]);
    assert_eq!(e.not_held_from(&z).unwrap(), []);
    assert_eq!(nodes[0].engine.not_held_from(&x).unwrap(), []);
}

// spec/sync-store.md §1 Repair: chunks a peer deleted that an own write links are written again, and nothing else is:
// the value reads as before, at who lost them too; what they end with is the own write's; none where a commit waits on
// the aspect, where the node may not write, or where only a replaced value held them.
#[test]
fn a_chunk_lost_at_a_peer_is_written_again() {
    let mut nodes = Nodes::new(2, 10).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let blob = osis_schema::Aspect::<Value>::new("t:blob.0", &TEST);
    let bytes = |seed: u64| { let mut b = vec![0u8; 1 << 20]; SeededRng::from_u64(seed).fill_bytes(&mut b); b };
    for (role, ends) in [(osis_base::Role::Write, None), (osis_base::Role::Write, Some(3_600_000)), (osis_base::Role::Read, None)] {
        let mut m = Mutation::new();
        let t = nodes[0].engine.new_thing(&mut m, who[0]);
        m.set(t, &blob, &Value::Bytes(bytes(1))).unwrap();
        nodes[0].commit(m).unwrap();
        nodes[0].engine.grant(&t, who[1], &grant(role)).unwrap();
        nodes[1].engine.hold(osis_base::Strong(t)).unwrap();
        let hand = |nodes: &mut Vec<Peer>, from: usize, to: usize| {
            let has = nodes[to].engine.commit_ids();
            let mut ids: Vec<_> = nodes[from].engine.commit_ids().into_iter().filter(|c| !has.contains(c)).map(|c| (nodes[from].engine.header(&c).unwrap(), c)).filter(|(h, _)| h.aspects.iter().any(|a| a.tid == t)).map(|(h, c)| (h.kind != osis_commit::Kind::Role, h.ts, c)).collect();
            ids.sort();
            for (.., c) in ids {
                let pk = nodes[from].engine.package(&c).unwrap().unwrap();
                nodes[to].receive(&pk).unwrap();
            }
            nodes[to].engine.passes_in_flight(&Default::default()).unwrap();
        };
        hand(&mut nodes, 0, 1);
        let writer = usize::from(role == osis_base::Role::Write);
        // the writer changes a byte, so its commit links the rest of the first value's chunks
        let mut now = bytes(1);
        now[700_000] ^= 1;
        let old = nodes[writer].engine.live_trees(&t).unwrap().blobs;
        let mut m = Mutation::new();
        m.set(t, &blob, &Value::Bytes(now.clone())).unwrap();
        let end = ends.map(|ms| osis_base::Time(nodes[writer].engine.wall().0 + ms));
        if let Some(at) = end {
            m.expires(t, &blob, at).unwrap();
        }
        nodes.iter().for_each(|p| p.clock.advance(1_000));
        nodes[writer].commit(m).unwrap();
        hand(&mut nodes, writer, 1 - writer);
        let live = nodes[writer].engine.live_trees(&t).unwrap().blobs;
        let (kept, replaced): (Vec<_>, Vec<_>) = old.into_iter().partition(|b| live.contains(b));
        assert!(kept.len() > 2 && !replaced.is_empty());
        if role == osis_base::Role::Read {
            assert_eq!(nodes[1].engine.relink(&kept.iter().copied().collect(), &[t].into()).unwrap(), None, "a reader");
        }
        let e = &mut nodes[writer].engine;
        assert_eq!(e.relink(&replaced.into_iter().collect(), &[t].into()).unwrap(), None, "of a replaced value alone");
        let lost: std::collections::BTreeSet<_> = kept[..2].iter().copied().collect();
        let mut waiting = nodes[writer].copy().unwrap();
        let c = nodes[writer].engine.relink(&lost, &[t].into()).unwrap().expect("a repair");
        assert_eq!(nodes[writer].engine.header(&c).unwrap().ends(0), end.map(|t| t.0));
        let after = nodes[writer].engine.live_trees(&t).unwrap().blobs;
        assert!(lost.iter().all(|b| !after.contains(b)));
        assert!(live.iter().filter(|b| after.contains(b)).count() + lost.len() + 2 >= live.len(), "the rest is linked as it was");
        hand(&mut nodes, writer, 1 - writer);
        for p in &mut nodes {
            assert_eq!(p.engine.get_full(&t, &blob.name()).unwrap(), Some(Value::Bytes(now.clone())));
        }
        if writer == 1 {
            // one more write of the other, ahead of this node's clock, waits on the aspect
            let mut far = nodes[0].copy().unwrap();
            far.clock.advance(3 * osis_base::format::MAX_DRIFT_MS);
            let mut m = Mutation::new();
            m.set(t, &blob, &Value::Bytes(bytes(2))).unwrap();
            let c = far.commit(m).unwrap().unwrap();
            let pk = far.engine.package(&c).unwrap().unwrap();
            waiting.receive(&pk).unwrap();
            assert!(waiting.engine.pends(&c));
            assert_eq!(waiting.engine.relink(&lost, &[t].into()).unwrap(), None);
        }
    }
}

// spec/sync-store.md §1 Repair: a repair asked for while a commit waits on the aspect is made once that one is judged, unasked,
// and once.
#[test]
fn a_repair_that_had_to_wait_is_made_after() {
    let mut nodes = Nodes::new(2, 10).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let set = |p: &mut Peer, t: Tid, k: &str, v: &str| {
        let mut m = Mutation::new();
        m.op(t, &BIG, PathOp { path: vec![PathSeg::Key(s(k))], op: Op::Set(s(v)) }).unwrap();
        p.clock.advance(1_000);
        p.commit(m).unwrap().unwrap()
    };
    let mut m = Mutation::new();
    let t = nodes[0].engine.new_thing(&mut m, who[0]);
    nodes[0].commit(m).unwrap();
    nodes[0].engine.grant(&t, who[1], &grant(osis_base::Role::Write)).unwrap();
    let mut bytes = vec![0u8; 1 << 20];
    SeededRng::from_u64(0).fill_bytes(&mut bytes);
    let mut text: String = bytes.iter().map(|b| char::from(b'a' + b % 26)).collect();
    set(&mut nodes[0], t, "large", &text);
    text.replace_range(700_000..700_001, "-");
    set(&mut nodes[0], t, "large", &text);
    nodes[1].engine.hold(osis_base::Strong(t)).unwrap();
    for c in nodes[0].engine.commit_ids() {
        let pk = nodes[0].engine.package(&c).unwrap().unwrap();
        nodes[1].receive(&pk).unwrap();
    }
    // one of the other's, ahead of this node's clock, waits on the aspect
    let ahead = 3 * osis_base::format::MAX_DRIFT_MS;
    nodes[1].clock.advance(ahead);
    let far = set(&mut nodes[1], t, "small", "brief");
    let pk = nodes[1].engine.package(&far).unwrap().unwrap();
    let p = &mut nodes[0];
    p.receive(&pk).unwrap();
    assert!(p.engine.pends(&far));
    let lost: std::collections::BTreeSet<_> = p.engine.live_trees(&t).unwrap().blobs.into_iter().take(2).collect();
    let links = |p: &mut Peer| p.engine.live_trees(&t).unwrap().blobs.intersection(&lost).count();
    assert_eq!((p.engine.relink(&lost, &[t].into()).unwrap(), links(p)), (None, 2));
    let held = p.engine.commit_ids().len();
    p.clock.advance(ahead);
    p.engine.tick().unwrap();
    assert!(!p.engine.pends(&far));
    assert_eq!(links(p), 0, "written again");
    let after = p.engine.commit_ids().len();
    p.clock.advance(1_000);
    p.engine.tick().unwrap();
    assert!(after > held && p.engine.commit_ids().len() == after, "once");
    assert_eq!(p.engine.get_full(&t, &BIG.name()).unwrap(), Some(Value::Map([(s("large"), s(&text)), (s("small"), s("brief"))].into())));
}

// spec/crdt.md §9: a write that changes nothing is none, and leaves no chunk of what it was given
#[test]
fn a_write_that_changes_nothing_keeps_no_chunk() {
    let (mut p, t) = one();
    let large = s(&"large ".repeat(40_000));
    write(&mut p, t, "t:tags.0", vec![], Op::Add(large.clone())).unwrap();
    let held = p.backend.held_split();
    assert!(held.1 > 0, "it is held in chunks");
    assert_eq!(write(&mut p, t, "t:tags.0", vec![], Op::Add(large)), None, "it is a member already");
    assert_eq!((p.backend.held_split().1, p.backend.held_split().2), (held.1, held.2));
}
