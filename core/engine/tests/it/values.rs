//! What one node writes and reads of every kind of value, small and held in pages, loaded or not.

use crate::common::*;
use osis_base::{RefKind, Tid, Value};
use osis_crdt::{Op, PathOp, PathSeg};
use osis_crypto::{RngCore, SeededRng};
use osis_engine::Mutation;
use osis_engine::engine::listing::{CommitFrom, CommitPos, PartBody};
use osis_engine::peer::Peer;
use osis_schema::core_types as ct;

/// A node and a thing of its own, its history kept.
fn one() -> (Peer, Tid) {
    let mut p = Nodes::new(1, 6).peers.remove(0);
    let me = p.engine.tid();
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
        let me = p.engine.tid();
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
