//! What a commit waits for, what brings it on, and what keeps it meanwhile (spec/commits.md §4).

use crate::common::*;
use osis_base::{Classified, CommitId, ErrorClass, Strong, Tid, Time, Value};
use osis_commit::CommitBlob;
use osis_crdt::{Op, PathOp};
use osis_engine::{Ingested, Mutation, Reason};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

const HOUR: u64 = 3_600_000;

/// Node 0 made `x`, which node 1 reads and holds, and gave it an actor, which `minted` mints with.
fn two() -> (Vec<Peer>, Tid) {
    let mut nodes = Nodes::new(2, 12).peers;
    let who = [0, 1].map(|i| nodes[i].engine.node_actor());
    let mut m = Mutation::new();
    let x = nodes[0].engine.new_thing(&mut m, who[0]);
    nodes[0].commit(m).unwrap();
    nodes[0].engine.grant(&x, who[1], &grant(osis_base::Role::Read)).unwrap();
    let f = nodes[0].engine.make_actor(&x).unwrap().0;
    nodes[1].engine.hold(Strong(x)).unwrap();
    for p in on(&mut nodes[0], &x) {
        nodes[1].receive(&p).unwrap();
    }
    let record = nodes[0].engine.core.actor(&f).unwrap().clone();
    take(&mut nodes[1], &osis_commit::Record::Actor(record));
    nodes[1].engine.passes_in_flight(&BTreeSet::new()).unwrap();
    tick(&mut nodes, 1_000);
    (nodes, x)
}

fn tick(nodes: &mut [Peer], ms: u64) {
    for p in nodes {
        p.clock.advance(ms);
        p.tick().unwrap();
    }
}

/// `p` commits what `f` writes.
fn made(p: &mut Peer, f: impl FnOnce(&mut Mutation)) -> Package {
    let mut m = Mutation::new();
    f(&mut m);
    let c = p.engine.commit(m).unwrap().unwrap();
    p.clock.advance(1);
    p.engine.package(&c).unwrap().unwrap()
}

/// A thing node 0 minted with the actor of `x`, held by `x`: the commit making it. Node 1 has the strong to it, and not that.
fn minted(nodes: &mut [Peer], x: Tid) -> (Tid, Package) {
    let p = &mut nodes[0];
    let f = *p.engine.actors_of(&x).first().unwrap();
    let rec = p.engine.thing_record(f, None);
    let t = rec.tid();
    let strong = made(p, |m| _ = m.op(x, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(t)) }).unwrap());
    let mint = made(p, |m| _ = m.create(rec));
    nodes[1].receive(&strong).unwrap();
    (t, mint)
}

fn reads(p: &mut Peer, t: Tid) -> Option<Value> {
    p.engine.get(&t, &REG.name()).unwrap()
}

/// `pk` with the parts `keep` picks.
fn cut(pk: &Package, keep: impl Fn(&osis_commit::AspectEntry) -> bool) -> Package {
    let mut b = CommitBlob::decode(&pk.bytes).unwrap();
    let h = b.header.clone();
    b.parts.retain(|p| keep(&h.aspects[p.ai]));
    Package { bytes: b.encode(), ..pk.clone() }
}

/// `pk` with the last byte of part `i` another.
fn forged(pk: &Package, i: usize) -> Package {
    let mut b = CommitBlob::decode(&pk.bytes).unwrap();
    *b.parts[i].delta.last_mut().unwrap() ^= 1;
    Package { bytes: b.encode(), ..pk.clone() }
}

// Pending storage: a commit waits while an entry carries it, over an open too, and is as never received once none
// does; brought again it waits again. What it waits for comes: it applies, whatever came of its entry since.
#[test]
fn a_commit_waits_while_an_entry_carries_it() {
    let (mut nodes, x) = two();
    let (w, mint) = minted(&mut nodes, x);
    let write = made(&mut nodes[0], |m| _ = m.set(w, &REG, &s("text")).unwrap());
    for (let_go, again, opened) in [(false, false, false), (false, false, true), (true, false, false), (true, true, true)] {
        let p = &mut nodes[1].copy().unwrap();
        assert!(matches!(p.engine.ingest(&write.bytes, Vec::new()).unwrap(), Ingested::Pending(_, Reason::MissingGrant(_) | Reason::UnknownCreated(_))));
        if let_go {
            assert!(p.engine.release_entry(&write.id).unwrap());
            assert!(!p.engine.pends(&write.id) && !p.engine.entry_carried(&write.id));
        }
        if again {
            p.engine.ingest(&write.bytes, Vec::new()).unwrap();
        }
        if opened {
            p.restart(1).unwrap();
        }
        let waits = !let_go || again;
        assert_eq!(p.engine.pends(&write.id), waits);
        p.engine.ingest(&mint.bytes, Vec::new()).unwrap();
        assert_eq!(reads(p, w), waits.then(|| s("text")), "let go {let_go}, again {again}, opened {opened}");
        assert!(p.engine.pending().is_empty());
        p.engine.release_entry(&write.id).unwrap();
        assert_eq!(p.engine.header(&write.id).is_some(), waits, "one applied stays");
    }
}

// Copies: one waiting handed again costs a lookup, until it brings a part, or its wait is over; a part that is not
// what the header says is dropped alone, in whatever copy, and the true one taken.
#[test]
fn a_waiting_commit_handed_again() {
    let (mut nodes, x) = two();
    let (w, mint) = minted(&mut nodes, x);
    let both = made(&mut nodes[0], |m| {
        m.set(w, &REG, &s("text")).unwrap();
        m.op(w, &TAGS, PathOp { path: vec![], op: Op::Add(s("tag")) }).unwrap();
    });
    let half = cut(&both, |a| a.ak == REG.name());
    let examined = |p: &mut Peer, pk: &Package, n: usize| {
        osis_base::costs::take();
        (0..n).for_each(|_| assert!(matches!(p.engine.ingest(&pk.bytes, Vec::new()), Ok(Ingested::Pending(..)))));
        osis_base::costs::take().into_iter().filter(|c| c.0.starts_with("examine")).map(|c| c.2).sum::<u64>()
    };
    let p = &mut nodes[1];
    assert!(examined(p, &half, 1) > 0);
    assert_eq!(examined(p, &half, 5), 0);
    _ = p.engine.ingest(&forged(&half, 0).bytes, Vec::new());
    assert!(examined(p, &both, 1) > 0, "it brings a part");
    assert_eq!(examined(p, &both, 5), 0);
    p.engine.ingest(&mint.bytes, Vec::new()).unwrap();
    assert_eq!((reads(p, w), p.engine.get(&w, &TAGS.name()).unwrap()), (Some(s("text")), Some(Value::Set([s("tag")].into()))));
}

#[test]
fn a_part_that_is_not_what_its_header_says() {
    let (mut nodes, x) = two();
    let both = made(&mut nodes[0], |m| {
        m.set(x, &REG, &s("text")).unwrap();
        m.op(x, &TAGS, PathOp { path: vec![], op: Op::Add(s("tag")) }).unwrap();
    });
    let p = &mut nodes[1];
    let at = |pk: &Package, a: &osis_base::Ak| { let b = CommitBlob::decode(&pk.bytes).unwrap(); b.parts.iter().position(|y| b.header.aspects[y.ai].ak == *a).unwrap() };
    p.engine.ingest(&forged(&both, at(&both, &REG.name())).bytes, Vec::new()).unwrap();
    assert_eq!((reads(p, x), p.engine.get(&x, &TAGS.name()).unwrap()), (None, Some(Value::Set([s("tag")].into()))));
    p.engine.ingest(&both.bytes, Vec::new()).unwrap();
    assert_eq!(reads(p, x), Some(s("text")));
}

// spec/commits.md §4 Judged alone, A blob: one whose parts all have markers their commit does not take is refused, as one
// whose parts do not hash is, and not taken as the commit's header; beside a good part such a one is dropped alone.
#[test]
fn a_blob_of_parts_of_the_wrong_class_alone_is_refused() {
    let (mut nodes, x) = two();
    let pk = made(&mut nodes[0], |m| _ = m.set(x, &REG, &s("text")).unwrap());
    let good = CommitBlob::decode(&pk.bytes).unwrap();
    let a = &good.header.aspects[0];
    for beside in [false, true] {
        let mut cb = osis_commit::CommitBuilder::new(good.header.kind, good.header.ts, good.header.form);
        for ak in [LOG.name()].into_iter().chain(beside.then(|| REG.name())) {
            cb.aspects.push(osis_commit::AspectWrite::new(x, ak.clone(), a.lo, a.hi, good.parts[0].delta.to_vec()));
        }
        let b = sign(&mut nodes[0], cb);
        let p = &mut nodes[1].copy().unwrap();
        let r = p.engine.ingest(&b.encode(), Vec::new());
        assert_eq!(r.map_err(|e| e.class()), if beside { Ok(Ingested::Applied(b.id())) } else { Err(ErrorClass::BadInput) });
        assert_eq!((p.engine.header(&b.id()).is_some(), reads(p, x)), (beside, beside.then(|| s("text"))));
    }
}

// spec/commits.md §4 Verification: commits of one session whose ranges of counters overlap are void, the third that meets
// the first alone too, in whatever order they come.
#[test]
fn a_range_of_counters_used_by_one_of_two_before_it() {
    let (mut nodes, x) = two();
    let p = &mut nodes[0];
    let (form, author) = (session_of(p), p.engine.node_actor());
    let mut adds = |lo: u64, n: usize| {
        let ts = osis_base::Ts::make(p.engine.wall(), 0).unwrap();
        let none = Default::default();
        let mut b = osis_crdt::DeltaBuilder::new(&none, osis_crdt::Writer::new(ts, form.own_source(author, CommitId([0; 32])), lo));
        (0..n).for_each(|i| b.apply(&PathOp { path: vec![], op: Op::Add(s(&format!("{lo} {i}"))) }, &osis_crdt::AnyView).unwrap());
        let (fragment, r) = b.finish().unwrap();
        let cx = osis_commit::writer_ctx(form, osis_commit::Kind::Content, ts, author, r.lo, r.hi);
        let bytes = osis_crdt::encode_delta(&osis_crdt::Delta { nonce: [0; osis_crdt::NONCE_LEN], fragment }, &cx, None).unwrap();
        let mut cb = osis_commit::CommitBuilder::new(osis_commit::Kind::Content, ts, form);
        cb.aspects.push(osis_commit::AspectWrite::new(x, TAGS.name(), r.lo, r.hi, bytes));
        sign(p, cb).encode()
    };
    let all = [adds(1_000, 20), adds(1_005, 2), adds(1_010, 2)];
    let alone = adds(1_100, 1);
    let ids = all.each_ref().map(|b| CommitBlob::decode(b).unwrap().id());
    for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
        let p = &mut nodes[1].copy().unwrap();
        for i in order {
            p.engine.ingest(&all[i], Vec::new()).unwrap();
        }
        p.engine.ingest(&alone, Vec::new()).unwrap();
        assert_eq!(p.engine.get(&x, &TAGS.name()).unwrap(), Some(Value::Set([s("1100 0")].into())), "{order:?}");
        p.engine.check_index();
        // forgotten, they are void no more
        p.engine.forget_commits(&ids).unwrap();
        p.engine.ingest(&all[1], Vec::new()).unwrap();
        assert_eq!(p.engine.get(&x, &TAGS.name()).unwrap(), Some(Value::Set([s("1005 0"), s("1005 1"), s("1100 0")].into())), "{order:?}");
        p.engine.check_index();
    }
}

/// Sets aspects enough that the commit's list of them goes by link.
fn many(m: &mut Mutation, t: Tid) {
    for i in 0..osis_base::format::CHUNK_THRESHOLD / 1_000 + 4 {
        m.set(t, &ak(&format!("u:{}{i:05}.0", "a".repeat(1_000))), &s("v")).unwrap();
    }
}

// Verification, Copies: a false signature is refused at once, whatever of the header is away; a header list given by
// link is waited for, over an open, and a false copy of a part that came meanwhile gives way.
#[test]
fn a_commit_whose_lists_go_by_link() {
    let (mut nodes, x) = two();
    let pk = made(&mut nodes[0], |m| many(m, x));
    let mut false_one = CommitBlob::decode(&pk.bytes).unwrap();
    assert!(false_one.header.links.aspects.is_some());
    false_one.sigs.signatures = osis_crypto::Signatures::from_raw([&[9; osis_crypto::SIGNATURE_LEN][..]]).unwrap();
    for copy in [pk.clone(), forged(&pk, 0)] {
        let p = &mut nodes[1].copy().unwrap();
        assert_eq!(p.engine.ingest(&false_one.encode(), Vec::new()).unwrap_err().class(), ErrorClass::BadInput);
        assert!(p.engine.pending().is_empty());
        assert!(matches!(p.engine.ingest(&copy.bytes, Vec::new()).unwrap(), Ingested::Pending(_, Reason::WaitBlobs)));
        p.restart(1).unwrap();
        assert!(!p.engine.blob_wants().unwrap().missing.is_empty());
        p.engine.put_blobs(pk.blobs.clone()).unwrap();
        p.engine.ingest(&pk.bytes, Vec::new()).unwrap();
        assert!(p.engine.pending().is_empty());
        for a in nodes[0].engine.aspects(&x).unwrap().iter().filter(|a| a.as_str().starts_with("u:")) {
            assert_eq!(p.engine.get(&x, a).unwrap(), Some(s("v")));
        }
    }
}

// Unjudgeable: a commit on three things, two of them unknown: each part joins as its own thing's record comes, in
// either order; the rest reads meanwhile.
#[test]
fn each_part_joins_as_its_own_thing_is_known() {
    let (mut nodes, x) = two();
    // (all of one author's)
    let (known, mint) = minted(&mut nodes, x);
    nodes[1].receive(&mint).unwrap();
    let things = [0; 2].map(|_| minted(&mut nodes, x));
    let c = made(&mut nodes[0], |m| [known, things[0].0, things[1].0].into_iter().for_each(|t| _ = m.set(t, &REG, &s("text")).unwrap()));
    for order in [[0, 1], [1, 0]] {
        let p = &mut nodes[1].copy().unwrap();
        assert_eq!(p.engine.ingest(&c.bytes, Vec::new()).unwrap(), Ingested::Applied(c.id));
        assert_eq!(reads(p, known), Some(s("text")));
        for (n, i) in order.into_iter().enumerate() {
            p.engine.ingest(&things[i].1.bytes, Vec::new()).unwrap();
            assert_eq!(reads(p, things[i].0), Some(s("text")));
            assert_eq!(p.engine.pending().len(), 1 - n, "the other waits on");
        }
    }
}

// spec/crdt.md §9 View, spec/data-model.md §6: a large value whose blobs are not here reads as absent, and with it the element or entry it is
// of. A whole value written from that read leaves it where it is: it reads once the blobs came. What did read, and is left out, goes.
// An undo of that puts back what was there.
#[test]
fn what_does_not_read_is_not_removed_by_a_whole_write() {
    let (mut nodes, x) = two();
    let who = nodes[1].engine.node_actor();
    nodes[0].engine.grant(&x, who, &grant(osis_base::Role::Write)).unwrap();
    let kept = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    let setting = made(&mut nodes[0], |m| _ = m.set(x, &ct::RETENTION, &ct::RetentionSetting { default: Some(kept), ..Default::default() }).unwrap());
    for p in on(&mut nodes[0], &x) {
        nodes[1].receive(&p).unwrap();
    }
    nodes[1].receive(&setting).unwrap();
    tick(&mut nodes, 1_000);
    let big = |c: &str| s(&c.repeat(osis_base::format::CHUNK_THRESHOLD + 1_000));
    let (here, away, new) = (big("h"), big("a"), s("new"));
    let map = |kv: &[(&Value, &Value)]| Value::Map(kv.iter().map(|(k, v)| ((*k).clone(), (*v).clone())).collect());
    let some = Value::Enum(1, Some(Box::new(away.clone())));
    // (the aspect, what reads, what came without its blobs beside, what is written)
    let cases = [
        (TAGS.name(), Value::Set([here.clone()].into()), Value::Set([here.clone(), away.clone()].into()), Value::Set([new.clone()].into())),
        (BIG.name(), map(&[(&here, &new)]), map(&[(&here, &new), (&away, &new)]), map(&[(&new, &new)])),
        (BIG.name(), map(&[(&s("h"), &here)]), map(&[(&s("h"), &here), (&s("a"), &away)]), map(&[(&new, &new)])),
        (LIST.name(), Value::List(vec![here.clone()]), Value::List(vec![here.clone(), away.clone()]), Value::List(vec![new.clone()])),
        (ak("u:map.0"), map(&[(&s("h"), &here)]), map(&[(&s("h"), &here), (&s("a"), &some)]), map(&[(&new, &new)])),
    ];
    let len = |v: Option<Value>| match v {
        Some(Value::Set(x)) => x.len(),
        Some(Value::Map(x)) => x.len(),
        Some(Value::List(x)) => x.len(),
        v => panic!("{v:?}"),
    };
    for (ak, reads, both, now) in cases {
        for typed in [true, false] {
            let set = |m: &mut Mutation, v: &Value| match [TAGS, BIG, LIST].into_iter().find(|a| typed && a.name() == ak) {
                Some(a) => drop(m.set(x, &a, v).unwrap()),
                None => drop(m.set(x, &ak, v).unwrap()),
            };
            let (mut a, mut b) = (nodes[0].copy().unwrap(), nodes[1].copy().unwrap());
            let first = made(&mut a, |m| set(m, &reads));
            b.receive(&first).unwrap();
            let second = made(&mut a, |m| set(m, &both));
            assert!(!second.blobs.is_empty());
            // all of its blobs, or any one
            let (one, other) = (second.blobs[..1].to_vec(), second.blobs[second.blobs.len() - 1..].to_vec());
            for late in [second.blobs.clone(), one, other] {
                let mut b = b.copy().unwrap();
                b.engine.ingest(&second.bytes, second.blobs.iter().filter(|x| !late.contains(x)).cloned().collect()).unwrap();
                b.clock.advance(1_000);
                let written = made(&mut b, |m| set(m, &now));
                b.engine.put_blobs(late).unwrap();
                assert_eq!(len(b.engine.get(&x, &ak).unwrap()), 2, "{ak:?}, typed: {typed}: what is new, and what did not read");
                b.engine.revert(&written.id).unwrap().unwrap();
                assert_eq!(b.engine.get(&x, &ak).unwrap(), a.engine.get(&x, &ak).unwrap(), "{ak:?}, typed: {typed}: undone, what was there");
            }
        }
    }
}

// spec/versioning.md §2: a commit of a later format waits as it came, and holds nothing else back.
#[test]
fn a_commit_of_a_later_format_waits() {
    let (mut nodes, x) = two();
    let pk = made(&mut nodes[0], |m| _ = m.set(x, &REG, &s("later")).unwrap());
    let next = made(&mut nodes[0], |m| _ = m.set(x, &REG, &s("next")).unwrap());
    let Value::List(mut all) = osis_base::decode(&pk.bytes, &osis_base::Limits::DEFAULT).unwrap() else { panic!() };
    let Value::List(h) = &mut all[0] else { panic!() };
    h[0] = Value::Int(99);
    let later = osis_base::encode(&Value::List(all));
    let p = &mut nodes[1];
    assert!(matches!(p.engine.ingest(&later, Vec::new()).unwrap(), Ingested::Parked(_)));
    p.engine.ingest(&next.bytes, Vec::new()).unwrap();
    for _ in 0..2 {
        assert_eq!(p.engine.pending().iter().map(|x| x.1.clone()).collect::<Vec<_>>(), [Reason::Parked]);
        assert_eq!(reads(p, x), Some(s("next")));
        p.restart(1).unwrap();
    }
}

// §4 Judged again, spec/history.md §9: the node wakes for the first of what the clock brings, a commit ahead of it or
// an expiry, and for nothing past; a part that never came is waited for no longer than it lasts.
#[test]
fn what_the_clock_wakes_a_node_for() {
    let (mut nodes, x) = two();
    let (w, _) = minted(&mut nodes, x);
    let now = nodes[1].engine.wall().0;
    let wake = |p: &mut Peer| p.engine.clock_next().map(|t| t.0);
    // a write on a thing not known, ending in an hour, and one of two parts, the other never sent
    let brief = made(&mut nodes[0], |m| { m.set(w, &REG, &s("brief")).unwrap(); m.expires(w, &REG, Time(now + HOUR)).unwrap(); });
    let both = made(&mut nodes[0], |m| {
        m.set(x, &REG, &s("text")).unwrap();
        m.op(x, &TAGS, PathOp { path: vec![], op: Op::Add(s("tag")) }).unwrap();
        m.expires_all(Time(now + 3 * HOUR));
    });
    nodes[0].clock.advance(2 * HOUR);
    let ahead = made(&mut nodes[0], |m| _ = m.set(x, &REG, &s("ahead")).unwrap());
    let p = &mut nodes[1];
    assert!(matches!(p.engine.ingest(&ahead.bytes, Vec::new()).unwrap(), Ingested::Pending(_, Reason::Drift)));
    let due = wake(p).unwrap();
    assert!(due > now + HOUR && due <= now + 2 * HOUR, "{due}");
    p.engine.ingest(&brief.bytes, Vec::new()).unwrap();
    assert_eq!(wake(p), Some(now + HOUR));
    p.engine.ingest(&cut(&both, |a| a.ak == REG.name()).bytes, Vec::new()).unwrap();
    let missing = |p: &Peer, c: &CommitId| p.engine.commit_parts_missing().get(c).map_or(0, BTreeSet::len);
    assert_eq!(missing(p, &both.id), 1);
    p.clock.advance(HOUR + 1);
    p.tick().unwrap();
    assert!(!p.engine.pends(&brief.id), "gone at its end");
    assert_eq!(wake(p), Some(due));
    // its time come, a copy applies before any tick
    p.clock.advance(HOUR);
    assert_eq!(p.engine.ingest(&ahead.bytes, Vec::new()).unwrap(), Ingested::Applied(ahead.id));
    assert_eq!(reads(p, x), Some(s("ahead")));
    for opened in [false, true] {
        let mut q = p.copy().unwrap();
        q.clock.advance(2 * HOUR);
        if opened { q.restart(1).unwrap() } else { q.tick().unwrap() }
        assert_eq!(missing(&q, &both.id), 0);
        assert!(wake(&mut q).is_none_or(|t| t > q.engine.wall().0), "nothing due for good");
    }
}

// spec/history.md §14 What an undo needs: while a part that may be what it would restore is yet to come, an undo is
// refused, emptying nothing; it goes through once that came.
#[test]
fn an_undo_waits_for_what_it_may_restore() {
    let (mut nodes, x) = two();
    let who = nodes[1].engine.node_actor();
    let keep = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    let mut made_all = vec![made(&mut nodes[0], |m| _ = m.set(x, &ct::RETENTION, &ct::RetentionSetting { default: Some(keep), ..Default::default() }).unwrap())];
    nodes[0].engine.grant(&x, who, &grant(osis_base::Role::Write)).unwrap();
    made_all.extend(on(&mut nodes[0], &x));
    let text = |p: &mut Peer, v: &str| made(p, |m| _ = m.set(x, &REG, &s(v)).unwrap());
    let first = text(&mut nodes[0], "first");
    let old = text(&mut nodes[0], "old");
    let new = text(&mut nodes[0], "new");
    let p = &mut nodes[1];
    let bare = cut(&old, |_| false);
    for pk in made_all.iter().chain([&first, &bare, &new]) {
        p.receive(pk).unwrap();
    }
    p.engine.passes_in_flight(&BTreeSet::new()).unwrap();
    p.clock.advance(1_000);
    assert_eq!(p.engine.commit_parts_missing().get(&old.id).map_or(0, BTreeSet::len), 1);
    assert!(p.engine.revert(&new.id).is_err());
    assert_eq!(reads(p, x), Some(s("new")));
    p.receive(&old).unwrap();
    p.engine.revert(&new.id).unwrap().unwrap();
    assert_eq!(reads(p, x), Some(s("old")));
}

// spec/history.md §8 (a delta arriving later that an applied request names falls under it), §12 A released thing: a
// commit purges a value on `a` and writes `b`. A node lets `a` go, so holds the commit for `b` alone, and takes `a`
// again: the request counts there as before, whether the purged value's copy comes before it or after.
#[test]
fn a_purge_counts_on_a_thing_let_go_and_taken_again() {
    for value_first in [false, true] {
        let (mut nodes, x) = two();
        let ((a, pa), (b, pb)) = (minted(&mut nodes, x), minted(&mut nodes, x));
        nodes[0].engine.hold(Strong(a)).unwrap();
        let secret = made(&mut nodes[0], |m| _ = m.set(a, &REG, &Value::Str("secret".into())).unwrap());
        let request = made(&mut nodes[0], |m| {
            m.purge_commit(secret.id, a, REG.name());
            m.set(b, &REG, &Value::Str("beside".into())).unwrap();
        });
        for p in [&pa, &pb, &secret, &request] {
            nodes[1].receive(p).unwrap();
        }
        assert_eq!([a, b].map(|t| reads(&mut nodes[1], t)), [None, Some(Value::Str("beside".into()))]);
        let strong = |nodes: &mut [Peer], op: fn(Value) -> Op| {
            let p = made(&mut nodes[0], |m| _ = m.op(x, &ct::HOLDS, PathOp { path: vec![], op: op(Value::Strong(a)) }).unwrap());
            nodes[1].receive(&p).unwrap();
            nodes[1].engine.passes_in_flight(&BTreeSet::new()).unwrap();
        };
        strong(&mut nodes, Op::Remove);
        nodes[1].engine.released(&[a].into()).unwrap();
        assert_eq!([&secret, &request].map(|p| nodes[1].engine.holds_commit(&p.id)), [false, true], "`a` alone went");
        strong(&mut nodes, Op::Add);
        let again = if value_first { [&pa, &secret, &request] } else { [&pa, &request, &secret] };
        for p in again {
            nodes[1].receive(p).unwrap();
        }
        assert!([&secret, &request].iter().all(|p| nodes[1].engine.holds_commit(&p.id)), "`a` is held again");
        assert_eq!(reads(&mut nodes[1], a), None, "the value first: {value_first}");
    }
}

// spec/sync-status.md §2 (held elsewhere), spec/keys.md §12: what tells a leaving node that another holds its write is a
// blob of that very body, whole: none of the commit's other body, which ends, even where
// the first is a header alone, nor one a node made that held a part alone.
#[test]
fn a_blob_of_a_part_is_no_log_of_the_body() {
    use osis_engine::sync::{BodyId, Unit};
    let (mut nodes, x) = two();
    let u = Unit::Thing(x);
    let mut rng = osis_crypto::SeededRng::from_u64(0);
    let ends = Time(nodes[0].engine.wall().0 + HOUR);
    let keep = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    let rule = made(&mut nodes[0], |m| _ = m.set(x, &ct::RETENTION, &ct::RetentionSetting { default: Some(keep), ..Default::default() }).unwrap());
    let c = made(&mut nodes[0], |m| {
        m.set(x, &REG, &s("a")).unwrap();
        m.op(x, &TAGS, PathOp { path: vec![], op: Op::Add(s("tag")) }).unwrap();
        m.set(x, &ct::NAME, &"brief".to_string()).unwrap().expires(x, &ct::NAME, ends).unwrap();
    });
    let mut partly = nodes[1].copy().unwrap();
    partly.engine.ingest(&rule.bytes, Vec::new()).unwrap();
    partly.engine.ingest(&cut(&c, |a| a.ak == REG.name()).bytes, Vec::new()).unwrap();
    for p in [&rule, &c] {
        nodes[1].receive(p).unwrap();
    }
    let mut sealed = |p: &mut Peer| -> Vec<_> {
        let all = p.engine.unit_entries(&u, &c.id).unwrap();
        all.iter().filter(|e| !e.parts.is_empty()).map(|e| p.engine.seal_entry(&u, e, &[], &mut rng).unwrap().unwrap()).collect()
    };
    let (whole, part) = (sealed(&mut nodes[0]), sealed(&mut partly));
    assert_eq!((whole.len(), part.len()), (2, 1));
    let e = &mut nodes[1].engine;
    for m in whole.iter().chain(&part) {
        e.open_entry(&u, &m.wrap, &m.bytes).unwrap();
        assert_eq!(e.blob_commit(&m.id), Some(c.id), "control: known");
    }
    for m in &whole {
        let body: BodyId = e.blob_body(&m.id).unwrap();
        assert_eq!(e.logs_of(&u, &body).unwrap(), [m.id], "{body:?}");
    }
    // what lasts purged, its header alone stays for good, which the blob that ends does not hold
    let purge = made(&mut nodes[0], |m| [&REG.name(), &TAGS.name()].into_iter().for_each(|ak| _ = m.purge_commit(c.id, x, (*ak).clone())));
    let p = &mut nodes[1];
    p.receive(&purge).unwrap();
    let header = p.engine.unit_bodies(&u, &c.id).unwrap().iter().map(|e| e.id()).find(|id| id.header).expect("a lasting header");
    assert_eq!(p.engine.logs_of(&u, &header).unwrap(), []);
}
