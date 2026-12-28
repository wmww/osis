//! What a commit waits for, what brings it on, and what keeps it meanwhile (spec/commits.md §4).

use crate::common::*;
use osis_base::{Classified, CommitId, ErrorClass, Strong, Tid, Time, Value};
use osis_commit::CommitBlob;
use osis_crdt::{Op, PathOp};
use osis_engine::peer::{Package, Peer};
use osis_engine::{Ingested, Mutation, Reason};
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

const HOUR: u64 = 3_600_000;

/// Node 0 made `x`, which node 1 reads and holds.
fn two() -> (Vec<Peer>, Tid) {
    let mut nodes = Nodes::new(2, 12).peers;
    let who = [0, 1].map(|i| nodes[i].engine.tid());
    let mut m = Mutation::new();
    let x = nodes[0].engine.new_actor_in(&mut m, who[0]);
    nodes[0].commit(m).unwrap();
    nodes[0].engine.grant(&x, who[1], &grant(osis_base::Role::Read)).unwrap();
    nodes[1].engine.hold(Strong(x)).unwrap();
    for p in on(&mut nodes[0], &x) {
        nodes[1].receive(&p).unwrap();
    }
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

/// A thing minted with `x`, held by it: the commit making it.
fn minted(p: &mut Peer, x: Tid) -> (Tid, Package) {
    let rec = p.engine.thing_record(x, None);
    let mut t = None;
    let pk = made(p, |m| {
        let made = *t.insert(m.create(rec));
        m.op(x, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(made)) }).unwrap();
    });
    (t.unwrap(), pk)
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
    let (w, mint) = minted(&mut nodes[0], x);
    let write = made(&mut nodes[0], |m| _ = m.set(w, &REG, &s("text")).unwrap());
    for (let_go, again, opened) in [(false, false, false), (false, false, true), (true, false, false), (true, true, true)] {
        let p = &mut nodes[1].copy().unwrap();
        assert!(matches!(p.engine.ingest(&write.bytes, Vec::new()).unwrap(), Ingested::Pending(_, Reason::MissingChain(_) | Reason::UnknownCreated(_))));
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
    let (w, mint) = minted(&mut nodes[0], x);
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
    false_one.sigs.signature = osis_crypto::Signature::from_slice(&[9; osis_crypto::SIGNATURE_LEN]).unwrap();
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
    let things = [0; 2].map(|_| minted(&mut nodes[0], x));
    let c = made(&mut nodes[0], |m| [x, things[0].0, things[1].0].into_iter().for_each(|t| _ = m.set(t, &REG, &s("text")).unwrap()));
    for order in [[0, 1], [1, 0]] {
        let p = &mut nodes[1].copy().unwrap();
        assert_eq!(p.engine.ingest(&c.bytes, Vec::new()).unwrap(), Ingested::Applied(c.id));
        assert_eq!(reads(p, x), Some(s("text")));
        for (n, i) in order.into_iter().enumerate() {
            p.engine.ingest(&things[i].1.bytes, Vec::new()).unwrap();
            assert_eq!(reads(p, things[i].0), Some(s("text")));
            assert_eq!(p.engine.pending().len(), 1 - n, "the other waits on");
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
    let (w, _) = minted(&mut nodes[0], x);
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
    let who = nodes[1].engine.tid();
    let keep = ct::RetentionEntry { history: Some(osis_schema::History::Forever), ..Default::default() };
    let mut made_all = vec![made(&mut nodes[0], |m| _ = m.set(x, &ct::RETENTION, &ct::RetentionSetting { default: Some(keep), ..Default::default() }).unwrap())];
    nodes[0].engine.grant(&x, who, &grant(osis_base::Role::Write)).unwrap();
    made_all.extend(on(&mut nodes[0], &x).pop());
    let text = |p: &mut Peer, v: &str| made(p, |m| _ = m.set(x, &REG, &s(v)).unwrap());
    let first = text(&mut nodes[0], "first");
    let old = text(&mut nodes[0], "old");
    let new = text(&mut nodes[0], "new");
    let p = &mut nodes[1];
    let bare = cut(&old, |_| false);
    for pk in [&made_all[0], &made_all[1], &first, &bare, &new] {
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
        let ((a, pa), (b, pb)) = (minted(&mut nodes[0], x), minted(&mut nodes[0], x));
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

// spec/sync-store.md §3 Taken on their own signature: a role commit whose grants a later build encoded waits under its
// thing's own units, whose writers alone bring one; from a permissions unit, which anyone may write to, it is not taken.
#[test]
fn a_role_commit_of_a_later_build_is_not_taken_from_a_permissions_unit() {
    use osis_engine::sync::{Opened, Unit};
    let (mut nodes, x) = two();
    let who = nodes[1].engine.tid();
    let c = nodes[0].engine.sign_role(&x, None, &[(who.into(), Some(grant(osis_base::Role::Write)))], &[]).unwrap().unwrap();
    let mut b = CommitBlob::decode(&on(&mut nodes[0], &x).into_iter().find(|p| p.id == c).unwrap().bytes).unwrap();
    let mut h = b.header.clone();
    let ai = h.aspects.iter().position(|a| a.ak.as_str() == "roles.0").unwrap();
    let part = b.parts.iter_mut().find(|p| p.ai == ai).unwrap();
    let Value::List(mut delta) = osis_base::decode(&part.delta, &osis_base::Limits::DEFAULT).unwrap() else { panic!() };
    let Some(Value::List(body)) = delta.last_mut() else { panic!() };
    body[0] = Value::Int(99);
    part.delta = osis_base::encode(&Value::List(delta));
    let rec = nodes[0].engine.get_typed(&x, &ct::CREATED).unwrap().unwrap();
    h.aspects[ai].hash = osis_crypto::delta_hash(&osis_crypto::dedup_secret(rec.nonce()), &part.delta);
    b.sigs = osis_commit::Sigs::signed(&h.id(), nodes[0].engine.identity().actor().sign(), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
    b.header = h.clone();
    // in the open, as an entry of either unit
    let mut rng = osis_crypto::SeededRng::from_u64(0);
    let blob_key = osis_crypto::BlobKey::fresh(&mut rng);
    let env = osis_commit::seal_commit(&b, &h, |_| (), |(), _| Some((blob_key.secret().clone(), None)), &[], &mut rng).unwrap();
    let (key, bytes) = osis_blob::frame_under(blob_key, &osis_blob::Prefix::new([0; 16], None).unwrap(), &env.encode()).unwrap();
    let wrap = osis_blob::Wrap::Open(osis_crypto::open_wrap(&key, 0));
    let p = &mut nodes[1];
    let took = p.engine.open_entry(&Unit::permissions(x), &wrap, &bytes).unwrap();
    assert!(matches!(&took, Opened::Commit(_, Ingested::Refused(_, lacks)) if lacks.is_empty()), "{took:?}");
    assert!(!p.engine.pends(&h.id()) && p.engine.blob_commit(&osis_blob::blob_id(&bytes)).is_none(), "as never received");
    let took = p.engine.open_entry(&Unit::thing(x), &wrap, &bytes).unwrap();
    assert!(matches!(&took, Opened::Commit(_, Ingested::Pending(_, Reason::Parked))), "{took:?}");
}

// spec/sync-status.md §2 (held elsewhere), spec/keys.md §12: what tells a leaving node that another holds its write is a
// blob of that very body, whole: none of the commit's other body, which ends, even where
// the first is a header alone, nor one a node made that held a part alone.
#[test]
fn a_blob_of_a_part_is_no_log_of_the_body() {
    use osis_engine::sync::{BodyId, Unit};
    let (mut nodes, x) = two();
    let u = Unit::thing(x);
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
