//! Decoder differential (spec/crdt.md §3.3 rule 7, §2.3): the implementation's decoder and the
//! model's accept and reject the same mutated writer deltas and snapshots, and decode what both
//! accept to the same fragment.

use crate::codec::{decode_delta, decode_snapshot, encode_delta};
use crate::stamp::Interner;
use crate::testutil::frag;
use crate::testutil::{snap_cx, writer_cx};
use crate::wire::Delta;
use crdt_model::ops::Ty;
use crdt_model::stamp::Source as MSource;
use osis_base::Value;
use crdt_model::wire::{Ctx, decode_delta as m_decode_delta, decode_snapshot as m_decode_snapshot};

fn l(v: Vec<Value>) -> Value {
    Value::List(v)
}

fn int(i: i64) -> Value {
    Value::Int(i)
}

/// A source table's `Session` source `n` (node `[0 * 14, n]`, nonce zero).
fn session(n: u8) -> Value {
    Value::Bytes([[0; 14].as_slice(), &[n], &[0; 16]].concat())
}

/// Whether the implementation and the model accept `b` as a writer delta of session 1 at
/// counter range [7, 8).
fn accepts_delta(b: &[u8]) -> (bool, bool) {
    let w = crdt_model::ops::Writer::new(MSource::session(1, 0), 3 << 16, 7);
    let imp = decode_delta(b, &writer_cx(&w), &mut Interner::new(), None).is_ok();
    let model = m_decode_delta(b, &mut Ctx::writer(w.ts, w.source.clone(), w.lo, w.hi())).is_ok();
    (imp, model)
}

/// Whether the implementation and the model accept `b` as a snapshot.
fn accepts_snapshot(b: &[u8]) -> (bool, bool) {
    let imp = decode_snapshot(b, &snap_cx(), &mut Interner::new(), None).is_ok();
    let model = m_decode_snapshot(b, &mut Ctx::new(1 << 40, MSource::session(250, 0), 1)).is_ok();
    (imp, model)
}

// spec/crdt.md §2.3, §3.3 rule 7: every element of a writer's run is an own-source identity, so
// one past `hi` is out of range even when the run's first dot is not (shrunk from seed
// 2814254534854219504: the model checked only a run's first dot).
#[test]
fn run_past_counter_range_rejected() {
    // a text delta deleting own elements first..first+n-1 at the delta stamp
    let delta = |first: i64, n: i64| {
        let flag = l(vec![int(0), int(n - 1), int(0), Value::Bool(true)]);
        let run = l(vec![int(first), int(n), l(vec![]), l(vec![]), l(vec![]), l(vec![flag])]);
        osis_base::encode(&l(vec![Value::Bytes(vec![7; 16]), l(vec![]), l(vec![]), l(vec![int(9), l(vec![]), l(vec![]), l(vec![run])])]))
    };
    assert_eq!(accepts_delta(&delta(5, 2)), (true, true), "elements 5, 6 lie below lo");
    assert_eq!(accepts_delta(&delta(5, 4)), (false, false), "element 8 lies at hi");
}

// spec/crdt.md §3.3 rule 7 Prune: a snapshot is prune-stable, so it carries no write below its
// own reset, winning or not. A text element created at the reset (a replace) with a position
// write of another commit (`prev`, the creation being `cur`, when below): rejected below the
// reset, accepted above it.
#[test]
fn snapshot_write_below_own_reset_rejected() {
    // commit 1: source 1 at wall 2 (the reset and the creation of element 2); commit 2: source
    // 2 at wall `w` (a position write on it, to HEAD)
    let snap = |w: i64| {
        let commits = l(vec![l(vec![int(1), int(2), int(0), int(2)]), l(vec![int(2), int(w), int(0), int(4)])]);
        let run = l(vec![l(vec![int(1), int(2)]), int(1), l(vec![int(0), l(vec![l(vec![int(1), int(1)])])]), Value::Str("a".into()), l(vec![l(vec![int(0), int(2), int(0)])]), l(vec![])]);
        let text = l(vec![int(9), l(vec![int(1)]), l(vec![]), l(vec![run])]);
        let frontiers = l(vec![l(vec![int(1), int(0)]), l(vec![int(2), int(0)])]);
        let facts = crate::testutil::narrowest_facts(&commits);
        osis_base::encode(&l(vec![Value::Bytes(vec![3; 16]), l(vec![session(1), session(3)]), commits, text, frontiers, l(vec![]), facts]))
    };
    assert_eq!(accepts_snapshot(&snap(3)), (true, true), "position write above the reset");
    assert_eq!(accepts_snapshot(&snap(1)), (false, false), "position write below the reset");
    // the other write `winners` leaves out: a deleted text element's creation (source 2 at wall
    // 5), under a reset (source 1 at wall `w`) and a delete (source 1 at wall 9)
    let deleted = |w: i64| {
        let commits = l(vec![l(vec![int(1), int(w), int(0), int(4)]), l(vec![int(1), int(9 - w), int(0), int(5)]), l(vec![int(2), int(5), int(0), int(2)])]);
        let run = l(vec![l(vec![int(2), int(2)]), int(1), l(vec![int(0), l(vec![l(vec![int(3), int(1)])])]), l(vec![]), l(vec![]), l(vec![l(vec![int(0), int(0), int(2), Value::Bool(true)])])]);
        let text = l(vec![int(9), l(vec![int(1)]), l(vec![]), l(vec![run])]);
        let frontiers = l(vec![l(vec![int(1), int(0)]), l(vec![int(2), int(0)])]);
        let facts = crate::testutil::narrowest_facts(&commits);
        osis_base::encode(&l(vec![Value::Bytes(vec![3; 16]), l(vec![session(1), session(3)]), commits, text, frontiers, l(vec![]), facts]))
    };
    assert_eq!(accepts_snapshot(&deleted(3)), (true, true), "creation above the reset");
    assert_eq!(accepts_snapshot(&deleted(7)), (false, false), "deleted element's creation below the reset");
}

// spec/crdt.md §3.3 rule 7: a record carrying no write is rejected in every collection, as a
// run with none is: a set element or a map entry record with no reset, creation or write in
// its fragment (prune would drop it, though no write). The entry is an own earlier one (dot 5,
// below `lo`), so the record carries no implied creation.
#[test]
fn record_without_write_rejected() {
    let delta = |f: Value| osis_base::encode(&l(vec![Value::Bytes(vec![7; 16]), l(vec![]), l(vec![]), f]));
    let written = l(vec![int(0), l(vec![]), int(0), Value::Str("v".into())]);
    let unwritten = l(vec![int(0), l(vec![])]);
    let set = |f: Option<&Value>| delta(l(vec![int(6), l(vec![]), l(vec![]), l(vec![l(vec![int(7), l(vec![]), l(f.into_iter().cloned().collect())])])]));
    assert_eq!(accepts_delta(&set(Some(&written))), (true, true), "a set element holding its value");
    assert_eq!(accepts_delta(&set(Some(&unwritten))), (false, false), "a set element whose register holds no write");
    assert_eq!(accepts_delta(&set(None)), (false, false), "a set element holding nothing");
    let key = Value::Str("k".into());
    let map = |f: Option<&Value>| delta(l(vec![int(7), l(vec![]), l(vec![]), l(vec![l(vec![int(5), l(vec![]), key.clone(), l(f.into_iter().cloned().collect())])])]));
    assert_eq!(accepts_delta(&map(Some(&written))), (true, true), "an entry record holding a value");
    assert_eq!(accepts_delta(&map(Some(&unwritten))), (false, false), "an entry record whose fragment holds no write");
    assert_eq!(accepts_delta(&map(None)), (false, false), "an entry record holding nothing");
}

// spec/crdt.md §3.3 rule 7 Prune, §5.6: the records of one map dot are one entry, so prune keeps
// a write held in several of them in one only; a delta holding it in two is not prune-stable,
// though the write itself survives.
#[test]
fn write_copied_across_records_rejected() {
    let record = |k: &str| l(vec![int(5), l(vec![]), Value::Str(k.into()), l(vec![l(vec![int(0), l(vec![]), int(0), Value::Str("v".into())])])]);
    let delta = |recs: Vec<Value>| osis_base::encode(&l(vec![Value::Bytes(vec![7; 16]), l(vec![]), l(vec![]), l(vec![int(7), l(vec![]), l(vec![]), l(recs)])]));
    assert_eq!(accepts_delta(&delta(vec![record("a")])), (true, true), "the write in one record");
    assert_eq!(accepts_delta(&delta(vec![record("a"), record("b")])), (false, false), "the write in two records of the dot");
}

// spec/crdt.md §3.3 rule 7, §7: only a text element's creation, and that creation as a position
// write, is stamped with a `Derived` source (an embedded character); a snapshot's register write
// stamped with one is rejected. Sources: session 1, then `Derived` of its dot 2.
#[test]
fn derived_register_write_rejected() {
    // the register written by commit 1 at wall 2: of session 1 at counter 2, or of `Derived` at 1
    let snap = |derived: bool| {
        let (sources, src, ctr) = if derived { (vec![session(1), l(vec![int(1), int(2)])], 2, 1) } else { (vec![session(1)], 1, 2) };
        let commits = l(vec![l(vec![int(src), int(2), int(0), int(ctr)])]);
        let reg = l(vec![int(0), l(vec![]), int(1), int(5)]);
        let frontiers = l(vec![l(vec![int(1), int(0)])]);
        let facts = crate::testutil::narrowest_facts(&commits);
        osis_base::encode(&l(vec![Value::Bytes(vec![3; 16]), l(sources), commits, reg, frontiers, l(vec![]), facts]))
    };
    assert_eq!(accepts_snapshot(&snap(false)), (true, true), "stamped with the session");
    assert_eq!(accepts_snapshot(&snap(true)), (false, false), "stamped with the `Derived` source");
}

/// A run's grammar holds in a decode-only read too (`stream`: changed bytes fail rather than read
/// as what no writer wrote; the full check's re-encode refuses them anyway): an undelete's chars
/// one per element of its range, a list run's content one fragment per element, an element in
/// one run, an own dot never in array form.
#[test]
fn run_lengths_hold_in_a_decode_only_read() {
    let w = crdt_model::ops::Writer::new(MSource::session(1, 0), 3 << 16, 7);
    let cx = writer_cx(&w);
    let both = |b: &[u8]| {
        let full = decode_delta(b, &cx, &mut Interner::new(), None).is_ok();
        let only = crate::decode_checked(crate::Checked::verified(b), &cx, &mut Interner::new(), None).is_ok();
        (full, only)
    };
    let text = |chars: &str| {
        let flag = l(vec![int(0), int(1), int(0), Value::Bool(false), Value::Str(chars.into())]);
        let run = l(vec![int(5), int(2), l(vec![]), l(vec![]), l(vec![]), l(vec![flag])]);
        osis_base::encode(&l(vec![Value::Bytes(vec![7; 16]), l(vec![]), l(vec![]), l(vec![int(9), l(vec![]), l(vec![]), l(vec![run])])]))
    };
    assert_eq!(both(&text("ab")), (true, true), "an undelete of two elements with their chars");
    assert_eq!(both(&text("a")), (false, false), "one char short");
    assert_eq!(both(&text("abc")), (false, false), "one char over");
    // a list run creating three elements, each with its register
    let c = crate::testutil::history(&mut crate::testutil::rng(1), &[Ty::List(Box::new(Ty::Register))], 1, 2).remove(0);
    let cx = writer_cx(&c.w);
    let both = |b: &[u8]| (decode_delta(b, &cx, &mut Interner::new(), None).is_ok(), crate::decode_checked(crate::Checked::verified(b), &cx, &mut Interner::new(), None).is_ok());
    let bytes = encode_delta(&Delta { nonce: [7; 16], fragment: frag(&c.delta) }, &cx, None).unwrap();
    let top = osis_base::decode(&bytes, &osis_base::Limits::new(64, bytes.len())).unwrap();
    let list = |n: usize| {
        let mut v = top.clone();
        let Value::List(t) = &mut v else { panic!() };
        let Value::List(f) = &mut t[3] else { panic!() };
        let Value::List(runs) = &mut f[3] else { panic!() };
        let Value::List(run) = &mut runs[0] else { panic!() };
        assert_eq!(run[1], int(3));
        let Value::List(content) = &mut run[3] else { panic!() };
        content.resize(n, content[0].clone());
        osis_base::encode(&v)
    };
    assert_eq!(both(&list(3)), (true, true), "a fragment per element");
    assert_eq!(both(&list(2)), (false, false), "one short");
    assert_eq!(both(&list(4)), (false, false), "one over");
    let mut twice = top.clone();
    if let Value::List(t) = &mut twice
        && let Value::List(f) = &mut t[3]
        && let Value::List(runs) = &mut f[3]
    {
        runs.push(runs[0].clone());
    }
    assert_eq!(both(&osis_base::encode(&twice)), (false, false), "an element in two runs");
    let mut arrayed = top.clone();
    if let Value::List(t) = &mut arrayed
        && let Value::List(f) = &mut t[3]
        && let Value::List(runs) = &mut f[3]
        && let Value::List(run) = &mut runs[0]
    {
        run[0] = l(vec![int(0), run[0].clone()]);
    }
    assert_eq!(both(&osis_base::encode(&arrayed)), (false, false), "an own dot in array form");
}

/// A run's elements without content of their own (deleted chars) decode as one record, so a
/// run of `MAX_RUN` elements costs what its bytes do (notes/decode-bounds.md), not a record each.
#[test]
fn a_deleted_run_decodes_as_one_record() {
    use crdt_model::state::{Anchor, Composite, Content, Frag as MF, SeqElem};
    use crdt_model::stamp::{Dot as MD, Stamp as MS};
    let st = |c: u64| MS { ts: 5 << 16, dot: MD { source: MSource::session(1, 0), ctr: c } };
    let del = MS { ts: 6 << 16, dot: MD { source: MSource::session(2, 0), ctr: 1 } };
    let n = crate::wire::MAX_RUN;
    let at = |c: u64| if c == 1 { Anchor::Head } else { Anchor::Dot(st(c - 1).dot) };
    let elems = (1..=n).map(|c| (st(c).dot, SeqElem { created: Some((st(c), at(c))), content: Content::None, pos: vec![(st(c), at(c), None)], deleted: Some((del.clone(), true)), undel: None })).collect();
    let bytes = crate::testutil::snapshot_bytes(&frag(&MF::Seq { text: true, c: Composite::default(), elems }));
    let before = crate::seq_wire::RUN_RECORDS.with(|c| c.get());
    decode_snapshot(&bytes, &snap_cx(), &mut Interner::new(), None).unwrap();
    assert_eq!(crate::seq_wire::RUN_RECORDS.with(|c| c.get()) - before, 1, "records for a run of {n} deleted chars");
}

// spec/crdt.md §3.3 rule 7: every write stamp of a writer's delta is its commit's, at its ts and
// its source; a commit-table entry at the delta's counters but another ts, or of another source
// at the delta's ts, stamps none (the re-encode writes either back as read).
#[test]
fn a_writers_stamps_are_its_commits() {
    let w = crate::ops::Writer::new(crate::testutil::ts(3 << 16), crate::testutil::node(1), 7);
    let cx = crate::testutil::ctx_of(&w);
    let reg = |sources: Vec<Value>, commits: Vec<Value>, ci: i64| osis_base::encode(&l(vec![Value::Bytes(vec![7; 16]), l(sources), l(commits), l(vec![int(0), l(vec![]), int(ci), int(5)])]));
    let ok = |b: &[u8]| decode_delta(b, &cx, &mut Interner::new(), None).is_ok();
    assert!(ok(&reg(vec![], vec![], 0)), "its own stamp");
    assert!(!ok(&reg(vec![], vec![l(vec![int(0), int(4), int(0), int(7)])], 1)), "its source at another ts");
    assert!(!ok(&reg(vec![session(2)], vec![l(vec![int(1), int(3), int(0), int(7)])], 1)), "another source at its ts");
}

// spec/crdt.md §3.3 rule 1, §8: a snapshot's source table lists the sources its fragment uses,
// then only frontier-only sessions: an unused commit-form source at its end is bad input.
#[test]
fn a_snapshots_unused_source_is_a_session() {
    use crdt_model::state::{Anchor, Composite, Content, Frag as MF, SeqElem};
    use crdt_model::stamp::{Dot as MD, Stamp as MS};
    let st = |c: u64| MS { ts: 5 << 16, dot: MD { source: MSource::session(1, 0), ctr: c } };
    let el = SeqElem { created: Some((st(1), Anchor::Head)), content: Content::Char('a'), pos: vec![(st(1), Anchor::Head, None)], deleted: None, undel: None };
    let bytes = crate::testutil::snapshot_bytes(&frag(&MF::Seq { text: true, c: Composite::default(), elems: [(st(1).dot, el)].into() }));
    assert!(decode_snapshot(&bytes, &snap_cx(), &mut Interner::new(), None).is_ok());
    let mut v = osis_base::decode(&bytes, &osis_base::Limits::new(64, bytes.len())).unwrap();
    if let Value::List(t) = &mut v
        && let Value::List(srcs) = &mut t[1]
    {
        srcs.push(Value::Bytes(vec![5; 32]));
    }
    assert!(decode_snapshot(&osis_base::encode(&v), &snap_cx(), &mut Interner::new(), None).is_err());
}

/// Whether `b` is refused by the full check and by a decode-only read alike.
fn refused_both(b: &[u8], cx: &crate::wire::DeltaCtx) -> (bool, bool) {
    let full = match cx.kind {
        crate::wire::DeltaKind::Snapshot => decode_snapshot(b, cx, &mut Interner::new(), None).is_err(),
        _ => decode_delta(b, cx, &mut Interner::new(), None).is_err(),
    };
    (full, crate::decode_checked(crate::Checked::verified(b), cx, &mut Interner::new(), None).is_err())
}

// spec/crdt.md §3.2, §3.3 rule 1: the root tables' grammar holds in a decode-only read too:
// commit entries by source then strictly by ts, no entry for the delta's own
// commit, an own dot never in array form.
#[test]
fn table_grammar_holds_in_a_decode_only_read() {
    let w = crate::ops::Writer::new(crate::testutil::ts(3 << 16), crate::testutil::node(1), 7);
    let cx = crate::testutil::ctx_of(&w);
    let delta = |sources: Vec<Value>, commits: Vec<Value>, ci: Value| osis_base::encode(&l(vec![Value::Bytes(vec![7; 16]), l(sources), l(commits), l(vec![int(0), l(vec![]), ci, int(5)])]));
    assert_eq!(refused_both(&delta(vec![], vec![], int(0)), &cx), (false, false), "honest");
    assert_eq!(refused_both(&delta(vec![], vec![l(vec![int(0), int(3), int(0), int(7)])], int(1)), &cx), (true, true), "its own commit in the table");
    // a snapshot of a char of source 1 deleted by source 2, its tables as given
    use crdt_model::state::{Anchor, Composite, Content, Frag as MF, SeqElem};
    use crdt_model::stamp::{Dot as MD, Stamp as MS};
    let st = |n: u8, t: u64| MS { ts: t << 16, dot: MD { source: MSource::session(n, 0), ctr: 1 } };
    let el = SeqElem { created: Some((st(1, 5), Anchor::Head)), content: Content::None, pos: vec![(st(1, 5), Anchor::Head, None)], deleted: Some((st(2, 6), true)), undel: None };
    let honest = osis_base::decode(&crate::testutil::snapshot_bytes(&frag(&MF::Seq { text: true, c: Composite::default(), elems: [(st(1, 5).dot, el)].into() })), &osis_base::Limits::new(64, 1 << 20)).unwrap();
    let Value::List(top) = &honest else { panic!() };
    let (s1, s2) = match &top[1] {
        Value::List(x) => (x[0].clone(), x[1].clone()),
        _ => panic!(),
    };
    let snap = |sources: Vec<Value>, commits: Vec<Value>| {
        let mut t = top.clone();
        let facts = vec![int(1); commits.len()];
        (t[1], t[2], t[6]) = (l(sources), l(commits), l(facts));
        osis_base::encode(&l(t))
    };
    let (c1, c2) = match &top[2] {
        Value::List(x) => (x[0].clone(), x[1].clone()),
        _ => panic!(),
    };
    let sx = snap_cx();
    assert_eq!(refused_both(&snap(vec![s1.clone(), s2.clone()], vec![c1.clone(), c2.clone()]), &sx), (false, false), "honest snapshot");
    assert_eq!(refused_both(&snap(vec![s1.clone(), s2.clone()], vec![c2.clone(), c1.clone()]), &sx), (true, true), "sources out of order");
    let again = l(vec![int(2), int(0), int(0), int(1)]);
    assert_eq!(refused_both(&snap(vec![s1.clone(), s2.clone()], vec![c1, c2, again]), &sx), (true, true), "one source's ts not ascending");
}
