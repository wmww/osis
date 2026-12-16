//! Hostile input never produces a local error: a writer's forged copies of others' writes (a
//! snapshot carrying them under their stamps with other payloads, spec/validity.md §2.6 Copies)
//! are joined by copy order (spec/crdt.md §4.1) at every node, and each death they cause is dated
//! (spec/crdt.md §4.8, `bounds::Killed`), on the forger's own apply, at arrival, in a tick and
//! after a restart: no node fails, and all read alike.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::error::Error;
use crate::local_peer::LocalPeer;
use crate::Mutation;
use crdt_model::stamp::Source as MSource;
use crdt_model::state::Frag as MFrag;
use osis_base::{Ak, Classified, CommitId, ErrorClass, Tid, Ts, Value};
use osis_crdt::{CounterRange, DeltaCtx, DeltaKind, Fragment, Interner};
use osis_schema::core_types as ct;

fn ak() -> Ak {
    Ak::new("x:f.0").unwrap()
}

/// Admin 0, writer 1 (the forger) and reader 2 on a thing of 0 whose setting keeps the
/// aspect's history (so deaths date bodies, `bounds::dated_replaced_at`).
fn world() -> (LocalPeer, Tid) {
    LocalPeer::cached("retention::tests_forged::world", || {
        let day = osis_schema::History::AfterReplaced(86_400_000);
        let (mut lp, t) = super::tests::admin_writer_reader(Some(ct::RetentionSetting::of(ak(), day)));
        lp.sync_all().unwrap();
        lp.advance(60_000);
        (lp, t)
    })
}

/// Writer 1 signs a snapshot of `ak()` carrying `st` (its own apply joins it): `None` where the
/// forger cannot make it (not this property's concern), never an engine invariant broken.
fn forge(lp: &mut LocalPeer, t: Tid, st: Fragment) -> Option<CommitId> {
    let r = lp.peers[1].engine.run(|tx| {
        let (ts, node) = (tx.core.next_ts(), tx.core.tid());
        crate::retention::snapshot::build_snapshot(tx, t, ak(), st.into(), ts, node, Default::default(), Default::default(), None, false)
    });
    match r {
        Ok(c) => Some(c),
        Err(Error::Corrupt(m)) => panic!("the forger's own apply broke an engine invariant: {m}"),
        Err(_) => None,
    }
}

/// Peer `to` receives commit `c` of peer 1: a bad input is fine, a local error never.
fn deliver(lp: &mut LocalPeer, to: usize, c: &CommitId) {
    let pk = lp.peers[1].engine.package(c).unwrap().unwrap();
    if let Err(e) = lp.peers[to].receive(&pk.bytes, pk.blobs.clone()) {
        assert_ne!(e.class(), ErrorClass::Local, "peer {to} receiving a forged snapshot: {e}");
    }
}

/// Every peer ticks a day on and restarts: no local error; then all read `ak()` alike.
fn settle_alike(lp: &mut LocalPeer, t: Tid) {
    lp.advance(86_400_000);
    for (i, p) in lp.peers.iter_mut().enumerate() {
        p.tick().unwrap_or_else(|e| panic!("peer {i} ticking: {e}"));
        p.restart(i as u64).unwrap_or_else(|e| panic!("peer {i} reopening: {e}"));
    }
    let reads: Vec<Option<Value>> = lp.peers.iter_mut().map(|p| p.engine.get(&t, &ak()).unwrap()).collect();
    assert!(reads.iter().all(|r| *r == reads[0]), "all read alike: {reads:?}");
}

// spec/crdt.md §4.1 Copy order, §4.8, spec/validity.md §2.6 Copies: admin 0 adds 5 to a set;
// writer 1 forges a snapshot carrying that element's write under its stamp holding a weak
// reference (a reference sorts above an int, so the copy wins). Every node joins it, the
// forger's own apply included, the write dying nowhere (one write, whichever copy wins), and
// all read the forged value. Fails with a set element's write keyed by what its copy holds.
#[test]
fn a_forged_copy_of_a_set_element_fails_no_node() {
    let (mut lp, t) = world();
    let mut m = Mutation::new();
    m.op(t, &ak(), osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(Value::Int(5)) }).unwrap();
    lp.peers[0].commit(m).unwrap();
    lp.sync_all().unwrap();
    let st = lp.peers[1].engine.run(|tx| Ok(tx.state(&t, &ak())?.cloned().unwrap())).unwrap();
    let writes = st.writes();
    let (dot, ts) = writes.iter().find_map(|(d, ts)| Some((d.clone(), (*ts)?))).unwrap();
    let weak = Value::Weak(Tid::from_bytes([7; 15]));
    let empty = Fragment::default();
    let mut b = osis_crdt::DeltaBuilder::new(&empty, osis_crdt::Writer::new(ts, dot.src.clone(), dot.ctr));
    b.apply(&osis_crdt::PathOp { path: vec![], op: osis_crdt::Op::Add(weak.clone()) }, &osis_crdt::AnyView).unwrap();
    let forged = b.finish().unwrap().0;
    assert_eq!(forged.writes(), writes, "the copy is the write under its own stamp");
    let c = forge(&mut lp, t, forged).expect("the forger makes it");
    deliver(&mut lp, 0, &c);
    deliver(&mut lp, 2, &c);
    settle_alike(&mut lp, t);
    assert_eq!(lp.peers[2].engine.get(&t, &ak()).unwrap(), Some(Value::Set([weak].into_iter().collect())));
}

/// A model fragment as a snapshot's bytes carry it (`None`: no wire form, bad input).
fn carried(d: &MFrag) -> Option<Fragment> {
    let own = MSource::session(250, 0);
    let bytes = crdt_model::wire::encode_snapshot(d, &[], [3; 16], &mut crdt_model::wire::Ctx::new(1 << 40, own.clone(), 1));
    let MSource::Session(b) = own else { unreachable!() };
    let cx = DeltaCtx { ts: Ts::from_u64(1 << 40).unwrap(), own: osis_crdt::Source::session(osis_crdt::Session::from_bytes(&b)), range: CounterRange::EMPTY, kind: DeltaKind::Snapshot };
    osis_crdt::decode_snapshot(&bytes, &cx, &mut Interner::new(), None).ok().map(|s| s.fragment)
}

/// Writer 1 forges two snapshots carrying copies `a` and `b` of one write (one stamp, other
/// payloads); peer 0 receives them in that order, peer 2 reversed: no node fails, all read alike
/// (the forger's own applies included). What every node reads.
fn forged_pair(a: &MFrag, b: &MFrag) -> Option<Value> {
    let (mut lp, t) = world();
    let (fa, fb) = (carried(a).expect("a has a wire form"), carried(b).expect("b has a wire form"));
    let ca = forge(&mut lp, t, fa).expect("the forger makes a");
    lp.advance(10);
    let cb = forge(&mut lp, t, fb).expect("the forger makes b");
    for c in [&ca, &cb] {
        deliver(&mut lp, 0, c);
    }
    for c in [&cb, &ca] {
        deliver(&mut lp, 2, c);
    }
    settle_alike(&mut lp, t);
    lp.peers[2].engine.get(&t, &ak()).unwrap()
}

/// Model stamp `(t, (session 1, ctr))`, and its dot.
fn mstamp(t: u64, ctr: u64) -> crdt_model::stamp::Stamp {
    crdt_model::stamp::Stamp { ts: t << 16, dot: mdot(ctr) }
}

fn mdot(ctr: u64) -> crdt_model::stamp::Dot {
    crdt_model::stamp::Dot { source: MSource::session(1, 0), ctr }
}

// spec/crdt.md §4.1, §4.8, §5.5: copies of one value removal naming other references (and parts):
// one write, whichever wins; the element the losing copy hid shows again, the one the winning
// copy hides dies at the removal. Fails with a removal keyed by its reference and parts.
#[test]
fn forged_copies_of_a_value_removal_fail_no_node() {
    use crdt_model::state::{Composite, Elem as MElem, Removal};
    use crdt_model::value::Value as MValue;
    let (wa, wb) = (MValue::Weak([1; 15]), MValue::Weak([2; 15]));
    let elem = |ctr: u64, v: &MValue| (mdot(ctr), MElem { reset: None, frag: Some(Box::new(MFrag::Register { reset: None, write: Some((mstamp(5, ctr), v.clone())) })), gone: None });
    let removal = |v: &MValue| (mdot(9), MElem { reset: None, frag: None, gone: Some(Removal { stamp: mstamp(8, 9), value: v.clone(), seen: vec![(mdot(1), 3)] }) });
    let set = |elems: Vec<(crdt_model::stamp::Dot, MElem)>| MFrag::Set { c: Composite::default(), elems: elems.into_iter().collect() };
    let a = set(vec![elem(1, &wa), elem(2, &wb), removal(&wa)]);
    let b = set(vec![removal(&wb)]);
    // the copy naming B wins (the greater reference): B hidden, A shows again
    assert_eq!(forged_pair(&a, &b), Some(Value::Set([Value::Weak(Tid::from_bytes([1; 15]))].into_iter().collect())));
}

// spec/crdt.md §4.1, §5.1, §7: copies of one stamp, a register write and a text's reset at the
// aspect root (another encoding): the write implies the reset, so nothing dies. Fails without
// a register write standing for the reset of its stamp.
#[test]
fn a_forged_reset_copy_of_a_register_write_fails_no_node() {
    use crdt_model::state::Composite;
    let write = MFrag::Register { reset: None, write: Some((mstamp(5, 3), crdt_model::value::Value::Int(2))) };
    let reset = MFrag::Seq { text: true, c: Composite { reset: Some(mstamp(5, 3)), w: None }, elems: Default::default() };
    assert_eq!(forged_pair(&write, &reset), Some(Value::Int(2)));
}

// spec/crdt.md §4.1, §4.8 When, §5.7: an undelete and a forged delete copy of its flag write (one
// stamp): the delete wins the tie, so the element's creation dies at that stamp. Fails with a
// creation dying only by a delete stamped after the latest undelete.
#[test]
fn a_forged_delete_copy_of_an_undelete_fails_no_node() {
    use crdt_model::state::{Anchor as MAnchor, Composite, Content, SeqElem as MSeqElem};
    let text = |e: MSeqElem| MFrag::Seq { text: true, c: Composite::default(), elems: [(mdot(1), e)].into_iter().collect() };
    let mut undeleted = MSeqElem::new(mstamp(4, 1), MAnchor::Head, Content::Char('d'));
    undeleted.deleted = Some((mstamp(25, 7), false));
    undeleted.undel = Some('d');
    let deleted = MSeqElem::flag(mstamp(25, 7), true, None);
    assert_eq!(forged_pair(&text(undeleted), &text(deleted)), Some(Value::Str(String::new())));
}

// spec/crdt.md §3.3 rule 7, §2.1, §7: a position write and a delete forged on a register write's
// second embedded char stamped with the register write's own dot (at its stamp, the one stamp the
// char's creation beats there that the register write's reset does not prune) have no wire form:
// no node receives either. Fails with the decoders letting them in.
#[test]
fn a_write_forged_on_an_embedded_char_at_its_register_dot_has_no_wire_form() {
    use crdt_model::state::{Anchor as MAnchor, Composite, Content, SeqElem as MSeqElem};
    let s = mstamp(5, 3);
    let second = crdt_model::stamp::Dot { source: MSource::Derived(Box::new(mdot(3))), ctr: 2 };
    let text = |e: MSeqElem| MFrag::Seq { text: true, c: Composite::default(), elems: [(second.clone(), e)].into_iter().collect() };
    for forged in [text(MSeqElem::write(Content::None, vec![(s.clone(), MAnchor::Head, None)], None)), text(MSeqElem::flag(s.clone(), true, None))] {
        assert!(carried(&forged).is_none(), "{forged:?}");
    }
}

/// Register write `s` = `v` as a model fragment.
fn mstring(s: &crdt_model::stamp::Stamp, v: &str) -> MFrag {
    MFrag::Register { reset: None, write: Some((s.clone(), crdt_model::value::Value::Str(v.into()))) }
}

/// Text elements: register write `s`'s embedded chars `(Derived(s.dot), i)` with chars `cs` from
/// the first, created at `s`'s embedding stamps, chained from HEAD (a copy of the embedding).
fn membedded(s: &crdt_model::stamp::Stamp, cs: &str) -> std::collections::BTreeMap<crdt_model::stamp::Dot, crdt_model::state::SeqElem> {
    use crdt_model::state::{Anchor as MAnchor, Content, SeqElem as MSeqElem};
    let src = MSource::Derived(Box::new(s.dot.clone()));
    let mut prev = MAnchor::Head;
    let mut out = std::collections::BTreeMap::new();
    for (i, c) in cs.chars().enumerate() {
        let d = crdt_model::stamp::Dot { source: src.clone(), ctr: i as u64 + 1 };
        out.insert(d.clone(), MSeqElem::new(crdt_model::stamp::Stamp { ts: s.ts, dot: d.clone() }, prev, Content::Char(c)));
        prev = MAnchor::Dot(d);
    }
    out
}

// spec/crdt.md §7 The embedding is the register's, §4.8 Which write: register write "a" (t5) and
// a forged snapshot of the text carrying three chars' creations at its embedding's stamps (and
// the reset the register write implies, spec/crdt.md §3.3 rule 7): the
// join cuts them to the winning copy's one char, and the copies are one write, the register
// write, which wins: no node fails receiving either first, a tick or a restart, and all read
// "a". Fails with an embedded char's creation counted as a write of its own (a dead write with
// no superseder: Corrupt on receive).
#[test]
fn a_forged_copy_of_an_embedding_fails_no_node() {
    use crdt_model::state::Composite;
    let s = mstamp(5, 3);
    let text = MFrag::Seq { text: true, c: Composite { reset: Some(s.clone()), w: None }, elems: membedded(&s, "abc") };
    assert_eq!(forged_pair(&mstring(&s, "a"), &text), Some(Value::Str("a".into())));
}

// spec/crdt.md §4.1 Copy order, §7: a `Slots` snapshot holding register copy "ab" of `s` (t5)
// with its embedding and an insert after it, and a snapshot of register copy "é" of `s`, which
// wins by copy order: the text slot's embedded records follow it, the second char's creation cut,
// one write, no death: no node fails, all read alike. Fails with an embedded char's creation
// counted as a write of its own.
#[test]
fn an_embedding_losing_by_copy_order_fails_no_node() {
    use crdt_model::state::{Anchor as MAnchor, Composite, Content, SeqElem as MSeqElem};
    let s = mstamp(5, 3);
    let mut elems = membedded(&s, "ab");
    let second = crdt_model::stamp::Dot { source: MSource::Derived(Box::new(s.dot.clone())), ctr: 2 };
    elems.insert(mdot(10), MSeqElem::new(mstamp(6, 10), MAnchor::Dot(second), Content::Char('z')));
    let slots = MFrag::Slots { reg: Some(Box::new(mstring(&s, "ab"))), slots: [(9, MFrag::Seq { text: true, c: Composite { reset: Some(s.clone()), w: None }, elems })].into_iter().collect() };
    assert!(forged_pair(&slots, &mstring(&s, "é")).is_some());
}

// spec/crdt.md §7 Embedding, Canonical form: a node holding a char of a text gets a forged
// text holding register write "c"'s embedding (its reset and char) and another char, then the
// register write, which re-encodes the position as `Slots` though the read (the text, chosen)
// stays "qac". Each order, the node reopened holds the state its bodies rebuild (a debug check
// on close) and reads alike. Fails with a register slot a join adds not reported as a change
// (the joined state never stored).
#[test]
fn a_register_write_joining_a_text_holding_its_embedding_is_stored() {
    use crdt_model::state::{Anchor as MAnchor, Composite, Content, SeqElem as MSeqElem};
    let s = mstamp(5, 3);
    let first = MFrag::Seq { text: true, c: Composite::default(), elems: [(mdot(1), MSeqElem::new(mstamp(7, 1), MAnchor::Head, Content::Char('q')))].into_iter().collect() };
    let mut elems = membedded(&s, "c");
    elems.insert(mdot(4), MSeqElem::new(mstamp(6, 4), MAnchor::Head, Content::Char('a')));
    let text = MFrag::Seq { text: true, c: Composite { reset: Some(s.clone()), w: None }, elems };
    let (mut lp, t) = world();
    let made: Vec<CommitId> = [first, text, mstring(&s, "c")].iter().map(|f| forge(&mut lp, t, carried(f).expect("a wire form")).expect("the forger makes it")).collect();
    for (p, order) in [(0, [0, 2, 1]), (2, [0, 1, 2])] {
        for i in order {
            deliver(&mut lp, p, &made[i]);
        }
        lp.peers[p].restart(p as u64).unwrap();
        assert_eq!(lp.peers[p].engine.get(&t, &ak()).unwrap(), Some(Value::Str("qac".into())), "peer {p}");
    }
}

