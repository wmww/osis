//! Ops, diff, net effect and undo (spec/crdt.md §2.3, §4.5, §5, §9, spec/history.md §14).

use crate::delta::DeltaBuilder;
use crate::fragment::Fragment;
use crate::ops::{Op, PathOp, PathSeg, Writer, create, diff, diff_values};
use crate::stamp::{CounterRange, Dot, Source};
use crate::testutil::{TyView, build, frag, history, joined, mapply, node, ostate, sink_no_seq, ts, value, writer, wrote};
use crate::undo::{Undone, undo};
use crate::view::AnyView;
use crdt_model::r#gen::{Rng, random_value};
use crdt_model::ops::{Ty, Writer as MWriter};
use osis_base::{Tid, Value};
use proptest::prelude::*;

proptest! {
    /// §9: the structural diff equals the model's write for write (same dots, same stamps) and
    /// reaches the value; creation likewise.
    #[test]
    fn diff_matches_model(seed in any::<u64>()) {
        let ty = sink_no_seq();
        let mut r = crate::testutil::rng(seed | 1);
        let commits = history(&mut r, std::slice::from_ref(&ty), 2, 3);
        let mut mstate = None;
        for c in &commits {
            mapply(&mut mstate, c.delta.clone());
        }
        let state = ostate(&mstate);
        for k in 0..4u64 {
            let mv = random_value(&mut r, &ty, 0);
            let v = value(&mv);
            let mut mw = MWriter::new(crdt_model::stamp::Source::session(9, 0), ((100 + k) << 16) + 9, 1);
            let mut w = writer(&mw);
            let md = crdt_model::diff::diff(&mut mw, mstate.as_ref(), &ty, &mv);
            let d = diff(&mut w, Some(&state), &TyView(ty.clone()), &v).unwrap();
            prop_assert_eq!(d.clone(), md.as_ref().map(frag));
            prop_assert_eq!(w.range(), CounterRange { lo: mw.lo, hi: mw.hi() });
            let mut s = state.clone();
            if let Some(d) = d {
                s.join(d);
            }
            prop_assert_eq!(s.read(), Some(v.clone()));
            let mut mw = MWriter::new(crdt_model::stamp::Source::session(9, 0), 1 << 16, 1);
            let mut w = writer(&mw);
            prop_assert_eq!(create(&mut w, &TyView(ty.clone()), &v).unwrap(), frag(&crdt_model::ops::create(&mut mw, &ty, &mv)));
        }
    }

    /// §4.5: the path ops of one commit reads like the same ops committed one by one.
    #[test]
    fn batch_is_net_effect(seed in any::<u64>()) {
        let ty = sink_no_seq();
        let view = TyView(ty.clone());
        let mut r = crate::testutil::rng(seed | 1);
        let commits = history(&mut r, std::slice::from_ref(&ty), 1, 3);
        let mut mstate = None;
        for c in &commits {
            mapply(&mut mstate, c.delta.clone());
        }
        let base = ostate(&mstate);
        let ops = random_path_ops(&mut r, &ty, 6);
        let node = node(7);
        // one by one
        let mut seq_state = base.clone();
        let mut lo = 1;
        for (k, op) in ops.iter().enumerate() {
            let mut b = DeltaBuilder::new(&seq_state, Writer::new(ts((50 + k as u64) << 16), node.clone(), lo));
            if b.apply(op, &view).is_err() {
                continue;
            }
            if let Some((d, range)) = b.finish() {
                lo = range.hi;
                seq_state.join(d);
            }
        }
        // one delta
        let mut b = DeltaBuilder::new(&base, Writer::new(ts(90 << 16), node, 1));
        for op in &ops {
            let _ = b.apply(op, &view);
        }
        let mut batch_state = base.clone();
        if let Some((d, _)) = b.finish() {
            batch_state.join(d);
        }
        prop_assert_eq!(batch_state.read(), seq_state.read());
    }

    /// notes/api.md `edit`: the value diff applied to the base reaches the new value, and a
    /// concurrent change to a field the edit did not touch survives.
    #[test]
    fn diff_values_reach_the_new_value(seed in any::<u64>()) {
        let ty = sink_no_seq();
        let view = TyView(ty.clone());
        let mut r = crate::testutil::rng(seed | 1);
        let base = value(&random_value(&mut r, &ty, 0));
        let new = value(&random_value(&mut r, &ty, 0));
        let node = node(3);
        let mut w = Writer::new(ts(1 << 16), node.clone(), 1);
        let mut state = create(&mut w, &view, &base).unwrap();
        let ops = diff_values(Some(&base), &new, &view).unwrap();
        let mut b = DeltaBuilder::new(&state, Writer::new(ts(2 << 16), node, w.range().hi));
        for op in &ops {
            b.apply(op, &view).unwrap();
        }
        if let Some((d, _)) = b.finish() {
            state.join(d);
        }
        prop_assert_eq!(state.read(), Some(new));
    }

    /// §9: what a `Set` makes reads so still once the writes that end before the delta have (`Writer::renewing`), beside what only
    /// those had removed.
    #[test]
    fn a_set_leaves_nothing_that_ends_sooner(seed in any::<u64>()) {
        let ty = [sink_no_seq(), Ty::Text, crate::testutil::struct_list()][seed as usize % 3].clone();
        let view = TyView(ty.clone());
        let mut r = crate::testutil::rng(seed | 1);
        let [a, b] = [0, 0].map(|_| value(&random_value(&mut r, &ty, 0)));
        // a third is one of the two, so much of it is left as it is
        let new = [a.clone(), b.clone(), value(&random_value(&mut r, &ty, 0))][r.below(3)].clone();
        let mut state = create(&mut Writer::new(ts(1 << 16), node(3), 1), &view, &a).unwrap();
        let mut after = state.clone();
        let brief = node(4);
        let set = |st: &Fragment, w: Writer, v: &Value| {
            let mut d = DeltaBuilder::new(st, w);
            d.apply(&PathOp { path: vec![], op: Op::Set(v.clone()) }, &view).unwrap();
            let kept = d.kept().clone();
            (d.finish(), kept)
        };
        if let Some((d, _)) = set(&state, Writer::new(ts(2 << 16), brief.clone(), 1), &b).0 {
            state.join(d);
        }
        let w = || Writer::new(ts(3 << 16), node(5), 1);
        let ending: std::collections::BTreeSet<Dot> = set(&state, w(), &new).1.into_iter().filter(|d| d.src == brief).collect();
        if let (Some((d, _)), _) = set(&state, w().renewing(ending), &new) {
            state.join(d.clone());
            after.join(d);
        }
        prop_assert_eq!(state.read(), Some(new.clone()));
        let got = after.read().unwrap();
        prop_assert!(holds(&got, &new), "{got:?} of {new:?}");
    }
}

/// §9 View: what ends sooner than a `Set` is written again item by item, so an item that did not read stays where it is.
#[test]
fn a_list_written_again_keeps_what_did_not_read() {
    /// Cannot type 1.
    struct Old;
    impl crate::view::View for Old {
        fn encoding(&self) -> Option<crate::fragment::Encoding> {
            None
        }
        fn project<'a>(&self, v: &'a Value) -> Option<std::borrow::Cow<'a, Value>> {
            (*v != Value::Int(1)).then_some(std::borrow::Cow::Borrowed(v))
        }
        fn field(&self, _: u64) -> Option<Old> {
            None
        }
        fn field_default(&self, _: u64) -> Option<Value> {
            None
        }
        fn case(&self, _: u64) -> Option<Old> {
            None
        }
        fn element(&self) -> Option<Old> {
            Some(Old)
        }
        fn key(&self) -> Option<Old> {
            None
        }
    }
    fn set<V: crate::view::View>(st: &Fragment, w: Writer, v: Value, view: &V) -> Fragment {
        let mut b = DeltaBuilder::new(st, w);
        b.apply(&PathOp { path: vec![], op: Op::Set(v) }, view).unwrap();
        b.finish().unwrap().0
    }
    let list = |x: &[i64]| Value::List(x.iter().map(|c| Value::Int(*c)).collect());
    let brief = node(4);
    let mut st = create(&mut Writer::new(ts(1 << 16), node(3), 1), &AnyView, &list(&[0, 1])).unwrap();
    st.join(set(&st, Writer::new(ts(2 << 16), brief.clone(), 1), list(&[0, 1, 2]), &AnyView));
    let ends: std::collections::BTreeSet<Dot> = [Dot::new(brief, 1)].into();
    st.join(set(&st, Writer::new(ts(3 << 16), node(5), 1).renewing(ends.clone()), list(&[0, 2]), &Old));
    // (an item written again goes right after the one before it that read)
    assert_eq!(st.read(), Some(list(&[0, 2, 1])));
    st.remove_writes(&|d| ends.contains(d));
    assert_eq!(st.read(), Some(list(&[0, 2, 1])), "what ended is written again");
}

/// Whether `got` is `want`, but for more in its collections.
fn holds(got: &Value, want: &Value) -> bool {
    match (got, want) {
        (Value::Map(g), Value::Map(w)) => w.iter().all(|(k, v)| g.get(k).is_some_and(|x| holds(x, v))),
        (Value::Set(g), Value::Set(w)) => w.iter().all(|x| g.iter().any(|y| y == x)),
        (Value::Enum(a, Some(g)), Value::Enum(b, Some(w))) => a == b && holds(g, w),
        (Value::Str(g), Value::Str(w)) => {
            let mut g = g.chars();
            w.chars().all(|c| g.any(|x| x == c))
        }
        (Value::List(g), Value::List(w)) => {
            let mut g = g.iter();
            w.iter().all(|c| g.any(|x| holds(x, c)))
        }
        _ => got == want,
    }
}

/// Random path ops over the sink type: field sets, set add/remove, map put/remove, inc.
fn random_path_ops(r: &mut Rng, ty: &Ty, n: usize) -> Vec<PathOp> {
    let Ty::Struct(fields) = ty else { return vec![] };
    let mut out = Vec::new();
    for _ in 0..n {
        let ids: Vec<&u64> = fields.keys().collect();
        let id = *ids[r.below(ids.len())];
        let ft = &fields[&id];
        let path = vec![PathSeg::Field(id)];
        let op = match (ft, r.below(3)) {
            (Ty::Set(et), 0) => Op::Add(value(&random_value(r, et, 1))),
            (Ty::Set(et), 1) => Op::Remove(value(&random_value(r, et, 1))),
            (Ty::Map(kt, _), 0) => Op::Remove(value(&random_value(r, kt, 1))),
            (Ty::Map(kt, vt), 1) => {
                let k = value(&random_value(r, kt, 1));
                out.push(PathOp { path: vec![PathSeg::Field(id), PathSeg::Key(k)], op: Op::Set(value(&random_value(r, vt, 1))) });
                continue;
            }
            (Ty::Counter | Ty::Max | Ty::Min, 0) => Op::Inc(Value::Int(r.below(5) as i64 - 2)),
            (_, 2) => Op::Replace(value(&random_value(r, ft, 1))),
            _ => Op::Set(value(&random_value(r, ft, 1))),
        };
        out.push(PathOp { path, op });
    }
    out
}

/// §4.5: an element created and removed in one commit is omitted from the delta.
#[test]
fn created_and_removed_is_omitted() {
    let state = Fragment::default();
    let node = node(2);
    let view = AnyView;
    let mut b = DeltaBuilder::new(&state, Writer::new(ts(1 << 16), node, 1));
    b.apply(&PathOp { path: vec![], op: Op::Set(Value::Set([Value::Int(1)].into_iter().collect())) }, &view).unwrap();
    b.apply(&PathOp { path: vec![], op: Op::Add(Value::Int(2)) }, &view).unwrap();
    b.apply(&PathOp { path: vec![], op: Op::Remove(Value::Int(2)) }, &view).unwrap();
    let (d, range) = b.finish().unwrap();
    let Fragment::Set(s) = &d else { panic!("set") };
    assert_eq!(s.elems.loaded().len(), 1);
    // both creations consumed counters (§2.3)
    assert_eq!(range, CounterRange { lo: 1, hi: 3 });
    let mut st = Fragment::default();
    st.join(d);
    assert_eq!(st.read(), Some(Value::Set([Value::Int(1)].into_iter().collect())));
}

/// §4.5: a register written twice in one commit carries the last value; a later replace drops
/// earlier writes of the commit.
#[test]
fn last_write_and_replace_win() {
    let state = Fragment::default();
    let node = node(2);
    let view = AnyView;
    let m = |kv: &[(i64, i64)]| Value::Map(kv.iter().map(|(k, v)| (Value::Int(*k), Value::Int(*v))).collect());
    let mut b = DeltaBuilder::new(&state, Writer::new(ts(1 << 16), node, 1));
    b.apply(&PathOp { path: vec![], op: Op::Set(m(&[(1, 1), (2, 2)])) }, &view).unwrap();
    b.apply(&PathOp { path: vec![PathSeg::Key(Value::Int(1))], op: Op::Set(Value::Int(5)) }, &view).unwrap();
    assert_eq!(b.view().read(), Some(m(&[(1, 5), (2, 2)])));
    b.apply(&PathOp { path: vec![], op: Op::Replace(m(&[(3, 3)])) }, &view).unwrap();
    let (d, _) = b.finish().unwrap();
    let mut st = Fragment::default();
    st.join(d);
    assert_eq!(st.read(), Some(m(&[(3, 3)])));
}

/// §5.1: a replace at a nested register (a new or live map key, a struct field) writes no `R`
/// there, so its delta decodes (a nested register with a reset is malformed) and reads the value.
#[test]
fn nested_register_replace_decodes() {
    use crate::codec::{decode_delta, encode_delta};
    use crate::wire::{Delta, DeltaCtx, DeltaKind};
    let node = node(2);
    let st = |kv: &[(i64, i64)]| Value::Map(kv.iter().map(|(k, v)| (Value::Int(*k), Value::Int(*v))).collect());
    let cases: [(Fragment, PathOp, Value); 3] = [
        (Fragment::default(), PathOp { path: vec![PathSeg::Key(Value::Int(1))], op: Op::Replace(Value::Int(7)) }, st(&[(1, 7)])),
        (create(&mut Writer::new(ts(1 << 16), node.clone(), 1), &AnyView, &st(&[(1, 1)])).unwrap(), PathOp { path: vec![PathSeg::Key(Value::Int(1))], op: Op::Replace(Value::Int(7)) }, st(&[(1, 7)])),
        (Fragment::default(), PathOp { path: vec![PathSeg::Field(0)], op: Op::Replace(Value::Int(7)) }, Value::Map([(Value::Int(0), Value::Int(7))].into())),
    ];
    for (state, op, want) in cases {
        let view = if matches!(op.path[0], PathSeg::Field(_)) { TyView(Ty::Struct([(0, Ty::Register)].into())) } else { TyView(Ty::Map(Box::new(Ty::Register), Box::new(Ty::Register))) };
        let mut b = DeltaBuilder::new(&state, Writer::new(ts(2 << 16), node.clone(), 5));
        b.apply(&op, &view).unwrap();
        let (d, range) = b.finish().unwrap();
        let cx = DeltaCtx { ts: ts(2 << 16), own: node.clone(), range, kind: DeltaKind::Writer };
        let bytes = encode_delta(&Delta { nonce: [7; 16], fragment: d.clone() }, &cx, None).unwrap();
        let back = decode_delta(&bytes, &cx, &mut crate::stamp::Interner::new(), None).unwrap();
        assert_eq!(back.fragment, d, "{op:?}");
        let s = joined(&state, &back.fragment);
        assert_eq!(s.read(), Some(want), "{op:?}");
    }
}

/// §5.6 Ops, §1 (removal is final): removing drops only what the
/// remover had seen): writes under a key of several live records follow what they touch. x and y
/// put key 0 concurrently (`[1]`, `[2]`) and key 1 (`10`, `20`); z, holding both, writes key 0
/// `[1, 3]` (the delete of y's element goes into y's record, the new element into both) and key
/// 1 `30` (into both); w, who saw only x's puts, removes both keys. Key 0 reads `[3]`: y's
/// element stays deleted and z's insert stays; key 1 reads `30`, not y's overwritten `20`. A
/// remove resets every live record.
#[test]
fn key_writes_follow_what_they_touch() {
    let view = AnyView;
    let src = |i: u8| node(i);
    let list = |xs: &[i64]| Value::List(xs.iter().map(|x| Value::Int(*x)).collect());
    let map = |kv: Vec<(i64, Value)>| Value::Map(kv.into_iter().map(|(k, v)| (Value::Int(k), v)).collect());
    let write = |st: &Fragment, s: u8, t: u64, ops: Vec<PathOp>| wrote(st, s, t, &ops, &view);
    let set = |path: Vec<PathSeg>, v: Value| PathOp { path, op: Op::Set(v) };
    let key = |k: i64| vec![PathSeg::Key(Value::Int(k))];
    let empty = Fragment::default();
    let x = write(&empty, 1, 1, vec![set(vec![], map(vec![(0, list(&[1])), (1, Value::Int(10))]))]);
    let y = write(&empty, 2, 2, vec![set(vec![], map(vec![(0, list(&[2])), (1, Value::Int(20))]))]);
    let both = joined(&x, &y);
    let z = write(&both, 3, 3, vec![set(key(0), list(&[1, 3])), set(key(1), Value::Int(30))]);
    let Fragment::Map(m) = &z else { panic!("map") };
    let srcs: Vec<_> = m.entries.keys().map(|id| id.dot.src.clone()).collect();
    assert_eq!(srcs, vec![src(1), src(1), src(2), src(2)], "both keys' writes go into both records");
    let w = write(&x, 4, 4, vec![PathOp { path: vec![], op: Op::Remove(Value::Int(0)) }, PathOp { path: vec![], op: Op::Remove(Value::Int(1)) }]);
    let mut st = joined(&both, &z);
    assert_eq!(st.read(), Some(map(vec![(0, list(&[1, 3])), (1, Value::Int(30))])));
    st.join(w);
    assert_eq!(st.read(), Some(map(vec![(0, list(&[3])), (1, Value::Int(30))])));
    let gone = write(&st, 5, 5, vec![PathOp { path: vec![], op: Op::Remove(Value::Int(0)) }, PathOp { path: vec![], op: Op::Remove(Value::Int(1)) }]);
    st.join(gone);
    assert_eq!(st.read(), Some(map(vec![])));
}

/// §5.6 Ops, the same for text (deletes by flag) and each record removed in turn: x and y put
/// key 0 concurrently (`ab`, `cd`); z, holding both, deletes `b` and `c` and types `Z` at the
/// end. A remover that saw only x's put takes `a` and leaves `dZ`; one that saw only y's leaves
/// `aZ`; both, stamped above z's writes, take the key. Every rotation of the joins agrees.
#[test]
fn text_key_writes_follow_what_they_touch() {
    let view = TyView(Ty::Map(Box::new(Ty::Register), Box::new(Ty::Text)));
    let at = |path: Vec<PathSeg>, op: Op| PathOp { path, op };
    let write = |st: &Fragment, s: u8, t: u64, op: PathOp| wrote(st, s, t, &[op], &view);
    let key = || vec![PathSeg::Key(Value::Int(0))];
    let text = |s: &str| Value::Map([(Value::Int(0), Value::Str(s.into()))].into_iter().collect());
    let x = write(&Fragment::default(), 1, 1, at(key(), Op::Set(Value::Str("ab".into()))));
    let y = write(&Fragment::default(), 2, 2, at(key(), Op::Set(Value::Str("cd".into()))));
    let both = joined(&x, &y);
    let Some(Value::Map(m)) = both.read() else { panic!("map") };
    let Some(Value::Str(s)) = m.get(&Value::Int(0)) else { panic!("text") };
    let z = write(&both, 3, 3, at(key(), Op::Set(Value::Str(s.replace(['b', 'c'], "") + "Z"))));
    let gone = |seen: &Fragment, s: u8| write(seen, s, 4, at(vec![], Op::Remove(Value::Int(0))));
    for (removals, want) in [(vec![gone(&x, 4)], "dZ"), (vec![gone(&y, 5)], "aZ"), (vec![gone(&x, 4), gone(&y, 5)], "")] {
        let parts: Vec<Fragment> = [x.clone(), y.clone(), z.clone()].into_iter().chain(removals).collect();
        let want = if want.is_empty() { Value::Map(Default::default()) } else { text(want) };
        for rot in 0..parts.len() {
            let mut st = Fragment::default();
            parts.iter().cycle().skip(rot).take(parts.len()).for_each(|p| {
                st.join(p.clone());
            });
            assert_eq!(st.read(), Some(want.clone()), "{want:?}, rotation {rot}");
        }
    }
}

/// §5.6: a path op into a key with no live entry creates the entry holding the op's writes; two
/// writers doing so concurrently make two entries that read as one joined value; an op that
/// writes nothing creates nothing.
#[test]
fn path_op_into_absent_key() {
    let view = AnyView;
    let st = Fragment::default();
    let add = |src: u8, v: i64| wrote(&st, src, 1, &[PathOp { path: vec![PathSeg::Key(Value::Int(0))], op: Op::Add(Value::Int(v)) }], &view);
    let mut s = add(1, 1);
    assert_eq!(s.read(), Some(Value::Map([(Value::Int(0), Value::Set([Value::Int(1)].into_iter().collect()))].into_iter().collect())));
    s.join(add(2, 2));
    assert_eq!(s.read(), Some(Value::Map([(Value::Int(0), Value::Set([Value::Int(1), Value::Int(2)].into_iter().collect()))].into_iter().collect())));
    let mut b = DeltaBuilder::new(&st, Writer::new(ts(1 << 16), node(3), 1));
    // untyped, a remove from an absent value fails; typed, it is a no-op: either way no entry
    let _ = b.apply(&PathOp { path: vec![PathSeg::Key(Value::Int(0))], op: Op::Remove(Value::Int(1)) }, &view);
    assert!(b.finish().is_none());
}

/// §5.6, spec/versioning.md §5: typed, a path op into an absent key that writes nothing creates
/// no entry and consumes no counter; one going on through a struct field is refused (it would
/// create a partial struct).
#[test]
fn absent_key_typed() {
    let inner = Ty::Struct([(1, Ty::Register), (2, Ty::Set(Box::new(Ty::Register)))].into_iter().collect());
    let sets = TyView(Ty::Map(Box::new(Ty::Register), Box::new(Ty::Set(Box::new(Ty::Register)))));
    let structs = TyView(Ty::Map(Box::new(Ty::Register), Box::new(inner)));
    let st = Fragment::default();
    let node = node(4);
    let mut b = DeltaBuilder::new(&st, Writer::new(ts(1 << 16), node.clone(), 1));
    b.apply(&PathOp { path: vec![PathSeg::Key(Value::Int(0))], op: Op::Remove(Value::Int(1)) }, &sets).unwrap();
    b.apply(&PathOp { path: vec![PathSeg::Key(Value::Int(0))], op: Op::Add(Value::Int(2)) }, &sets).unwrap();
    let (d, range) = b.finish().unwrap();
    assert_eq!(range, CounterRange { lo: 1, hi: 3 }, "entry and element only: the no-op took no counter");
    let s = joined(&st, &d);
    assert_eq!(s.read(), Some(Value::Map([(Value::Int(0), Value::Set([Value::Int(2)].into_iter().collect()))].into_iter().collect())));
    let mut b = DeltaBuilder::new(&st, Writer::new(ts(1 << 16), node, 1));
    let partial = PathOp { path: vec![PathSeg::Key(Value::Int(0)), PathSeg::Field(1)], op: Op::Set(Value::Int(5)) };
    assert!(b.apply(&partial, &structs).is_err());
    assert!(b.finish().is_none());
}

/// §5.5, §5.6, §9, spec/data-model.md §6: large values compare by keyed content hash: two writes
/// of one content (other blob and key) are one set element, one map key, an unchanged register;
/// the read shows the lowest live dot's link (spec/crdt.md §5.5, §5.6).
#[test]
fn large_values_equal_by_hash() {
    use osis_base::{BlobId, Link};
    let view = AnyView;
    let link = |blob: u8| Value::link(Link { hash: [9; 32], blob: BlobId([blob; 32]), suite: 1, key: [blob; 32], salt: [0; 16] });
    let a = node(1);
    let b = node(2);
    // Set: concurrent adds of one content read once; an add of it again writes nothing.
    let set = |src: &Source, blob: u8| create(&mut Writer::new(ts(1 << 16), src.clone(), 1), &view, &Value::Set([link(blob)].into_iter().collect())).unwrap();
    let mut st = set(&a, 1);
    st.join(set(&b, 2));
    assert_eq!(st.read(), Some(Value::Set([link(3)].into_iter().collect())));
    // The read shows the link of the lowest live element in dot order, whatever the join order.
    let blob_of = |v: Option<Value>| match v {
        Some(Value::Set(s)) => s.iter().next().and_then(|v| if let Value::Link(l) = v { Some(l.blob) } else { None }),
        Some(Value::Map(m)) => m.keys().next().and_then(|v| if let Value::Link(l) = v { Some(l.blob) } else { None }),
        _ => None,
    };
    let Fragment::Set(s) = &st else { panic!("set") };
    let lowest = s.elems.values().next().and_then(|e| e.frag.as_ref()?.read());
    let mut st2 = set(&b, 2);
    st2.join(set(&a, 1));
    assert_eq!(blob_of(st.read()), blob_of(lowest.map(|v| Value::Set([v].into_iter().collect()))));
    assert_eq!(blob_of(st.read()), blob_of(st2.read()));
    let mut builder = DeltaBuilder::new(&st, Writer::new(ts(5 << 16), a.clone(), 2));
    builder.apply(&PathOp { path: vec![], op: Op::Add(link(4)) }, &view).unwrap();
    assert!(builder.finish().is_none());
    // Map: a put under an equal-hash key writes into the live entry.
    let m = |blob: u8, v: i64| Value::Map([(link(blob), Value::Int(v))].into_iter().collect());
    let mut st = create(&mut Writer::new(ts(1 << 16), a.clone(), 1), &view, &m(1, 1)).unwrap();
    st.join(create(&mut Writer::new(ts(1 << 16), b.clone(), 1), &view, &m(2, 2)).unwrap());
    assert_eq!(st.read().map(|v| if let Value::Map(m) = v { m.len() } else { 0 }), Some(1));
    let Fragment::Map(mf) = &st else { panic!("map") };
    let lowest = mf.entries.keys().next().and_then(|id| id.key().cloned());
    assert_eq!(blob_of(st.read()), blob_of(lowest.map(|k| Value::Map([(k, Value::Int(0))].into_iter().collect()))));
    let mut st2 = create(&mut Writer::new(ts(1 << 16), b.clone(), 1), &view, &m(2, 2)).unwrap();
    st2.join(create(&mut Writer::new(ts(1 << 16), a.clone(), 1), &view, &m(1, 1)).unwrap());
    assert_eq!(blob_of(st.read()), blob_of(st2.read()));
    // Register: a set to an equal-hash link is no write.
    let reg = create(&mut Writer::new(ts(1 << 16), a.clone(), 1), &view, &link(1)).unwrap();
    assert_eq!(diff(&mut Writer::new(ts(2 << 16), a, 2), Some(&reg), &view, &link(2)).unwrap(), None);
}

/// spec/crdt.md §5.6, §3.3: a remove and a put of one live map key in one delta (flows rewrite a
/// history entry as remove + put) encodes canonically.
#[test]
fn remove_then_put_same_key_round_trips() {
    use crate::codec::{decode_delta, encode_delta};
    use crate::stamp::Interner;
    use crate::wire::{Delta, DeltaCtx, DeltaKind};
    let view = AnyView;
    let a = node(1);
    let key = Value::Int(0);
    let mk = |v: u8| Value::Map([(key.clone(), Value::Bytes(vec![v; 4]))].into_iter().collect());
    let mut w = Writer::new(ts(1 << 16), a.clone(), 1);
    let st = create(&mut w, &view, &mk(1)).unwrap();
    for (src, lo) in [(a.clone(), 2), (node(2), 1), (Source::commit(osis_base::CommitId([9; 32])), 1)] {
        let mut builder = DeltaBuilder::new(&st, Writer::new(ts(5 << 16), src.clone(), lo));
        builder.apply(&PathOp { path: vec![], op: Op::Remove(key.clone()) }, &view).unwrap();
        builder.apply(&PathOp { path: vec![PathSeg::Key(key.clone())], op: Op::Set(Value::Bytes(vec![1; 4])) }, &view).unwrap();
        let (d, range) = builder.finish().unwrap();
        let cx = DeltaCtx { ts: ts(5 << 16), own: src.clone(), range, kind: DeltaKind::Writer };
        let delta = Delta { nonce: [7; 16], fragment: d };
        let bytes = encode_delta(&delta, &cx, None).unwrap();
        let back = decode_delta(&bytes, &cx, &mut Interner::new(), None);
        assert_eq!(back.as_ref().ok(), Some(&delta), "{back:?}");
    }
}

/// §9, §4.7: S is the state as read now. A struct field whose only write is gone reads
/// as absent, so the diff writes it again; a field whose value is still live is matched and not
/// rewritten (it keeps its expiry).
#[test]
fn diff_rewrites_value_less_field() {
    let ty = Ty::Struct([(0, Ty::Register), (1, Ty::Register)].into_iter().collect());
    let view = TyView(ty);
    let v = |a: i64, b: Option<i64>| Value::Map([(Value::Int(0), Value::Int(a))].into_iter().chain(b.map(|b| (Value::Int(1), Value::Int(b)))).collect());
    let first = node(1);
    let mut w1 = Writer::new(ts(1 << 16), first.clone(), 1);
    let st = create(&mut w1, &view, &v(1, Some(7))).unwrap();
    let mut w2 = Writer::new(ts(2 << 16), node(2), 1);
    let d = diff(&mut w2, Some(&st), &view, &v(2, Some(7))).unwrap().unwrap();
    let Fragment::Struct(s) = &d else { panic!("struct delta") };
    assert_eq!(s.fields.keys().copied().collect::<Vec<_>>(), vec![0], "the live field 1 is not rewritten");
    // the first delta expires: field 1 goes, field 0 keeps the second delta's value
    let mut st = st;
    st.remove_gone(&|d: &crate::stamp::Dot| d.src == first);
    st.join(d);
    assert_eq!(st.read(), Some(v(2, None)));
    let mut w3 = Writer::new(ts(3 << 16), node(3), 1);
    let d = diff(&mut w3, Some(&st), &view, &v(2, Some(7))).unwrap().unwrap();
    let Fragment::Struct(s) = &d else { panic!("struct delta") };
    assert_eq!(s.fields.keys().copied().collect::<Vec<_>>(), vec![1]);
    st.join(d);
    assert_eq!(st.read(), Some(v(2, Some(7))));
}

proptest! {
}

/// A map fragment holding only new keyed entries of its own (`own`: the delta's source and
/// counter range), resetting nothing.
fn put_only(f: &Fragment, own: &dyn Fn(&Dot) -> bool) -> bool {
    matches!(f, Fragment::Map(m) if m.meta.reset.is_none() && m.entries.iter().all(|(id, e)| own(&id.dot) && e.reset.is_none() && id.key.is_some() && e.frag.is_some()))
}

/// §5.6 `put_new`: a new entry whatever is live, carrying the value whole (an unchanged value
/// too) and resetting nothing; the key reads as the join of its live entries. A set into a live
/// key is no put (its entry is not the delta's own).
#[test]
fn map_put_new() {
    let view = AnyView;
    let a = node(1);
    let one = |v: i64| Value::Map([(Value::Int(0), Value::Int(v))].into_iter().collect());
    let mut w = Writer::new(ts(1 << 16), a.clone(), 1);
    let mut st = create(&mut w, &view, &one(1)).unwrap();
    for (t, v) in [(2u64, 1i64), (3, 7)] {
        let mut builder = DeltaBuilder::new(&st, Writer::new(ts(t << 16), a.clone(), t));
        builder.apply(&PathOp { path: vec![PathSeg::Key(Value::Int(0))], op: Op::Put(Value::Int(v)) }, &view).unwrap();
        let (d, range) = builder.finish().unwrap();
        let own = |x: &Dot| x.src == a && range.lo <= x.ctr && x.ctr < range.hi;
        assert!(put_only(&d, &own));
        // a set into the live key writes into an existing entry: not a put
        let mut builder = DeltaBuilder::new(&st, Writer::new(ts(t << 16), a.clone(), t));
        builder.apply(&PathOp { path: vec![PathSeg::Key(Value::Int(0))], op: Op::Set(Value::Int(v + 100)) }, &view).unwrap();
        let (s, range) = builder.finish().unwrap();
        let own = |x: &Dot| x.src == a && range.lo <= x.ctr && x.ctr < range.hi;
        assert!(!put_only(&s, &own));
        st.join(d);
        assert_eq!(st.read(), Some(one(v)));
    }
    let Fragment::Map(m) = &st else { panic!("map") };
    assert_eq!(m.entries.loaded().len(), 3);
    let rm = build(&st, Writer::new(ts(4 << 16), a, 4), &[PathOp { path: vec![], op: Op::Remove(Value::Int(0)) }], &view).unwrap().0;
    assert!(!put_only(&rm, &|_| true));
}

/// §5.6 `put_new` away from a map key: a register is written again; a composite (it would merge
/// with what is there) is refused.
#[test]
fn put_new_register_only() {
    let view = AnyView;
    let a = node(1);
    let st = Fragment::default();
    let mut b = DeltaBuilder::new(&st, Writer::new(ts(1 << 16), a.clone(), 1));
    assert!(b.apply(&PathOp { path: vec![], op: Op::Put(Value::Int(3)) }, &view).is_ok());
    for v in [Value::Set([Value::Int(1)].into_iter().collect()), Value::List(vec![Value::Int(1)]), Value::Map([(Value::Int(1), Value::Int(1))].into_iter().collect())] {
        let mut b = DeltaBuilder::new(&st, Writer::new(ts(2 << 16), a.clone(), 1));
        assert!(b.apply(&PathOp { path: vec![], op: Op::Put(v) }, &view).is_err());
    }
}

/// Two writers' concurrent puts of key `k` (two live entries), joined in either order.
fn concurrent_key() -> Vec<(TyView, Fragment, Value)> {
    let ty = Ty::Map(Box::new(Ty::Register), Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Register)].into_iter().collect())));
    let view = TyView(ty);
    let (na, nb) = (node(1), node(2));
    let k = Value::Str("k".into());
    let st = |a: (u64, &str)| Value::Map([(Value::Int(a.0 as i64), Value::Str(a.1.into()))].into_iter().collect());
    let mut w = Writer::new(ts(1 << 16), na.clone(), 1);
    let base = create(&mut w, &view, &Value::Map(Default::default())).unwrap();
    let put = |w: Writer, v: Value| build(&base, w, &[PathOp { path: vec![PathSeg::Key(k.clone())], op: Op::Set(v) }], &view).unwrap().0;
    let da = put(Writer::new(ts(2 << 16), na, 10), st((1, "a")));
    let db = put(Writer::new(ts(2 << 16), nb, 1), st((2, "b")));
    let both = Value::Map([(k.clone(), Value::Map([(Value::Int(1), Value::Str("a".into())), (Value::Int(2), Value::Str("b".into()))].into_iter().collect()))].into_iter().collect());
    [(&da, &db), (&db, &da)]
        .into_iter()
        .map(|(x, y)| {
            let mut s = joined(&base, x);
            s.join(y.clone());
            assert_eq!(s.read(), Some(both.clone()));
            (TyView(view.0.clone()), s, both.clone())
        })
        .collect()
}

/// Commits `op` on `s` as node 1 at ts 5, undoes it;
/// returns the undo delta and the state after it.
fn commit_and_undo(view: &TyView, s: &Fragment, op: PathOp) -> (Fragment, Fragment, Fragment) {
    let node = node(1);
    let mut b = DeltaBuilder::new(s, Writer::new(ts(5 << 16), node.clone(), 20));
    b.apply(&op, view).unwrap();
    let (d, range) = b.finish().unwrap();
    let s1 = joined(s, &d);
    let u = Undone { delta: &d, source: &node, range };
    let ud = undo(&mut Writer::new(ts(6 << 16), node.clone(), 40), &u, &s1, s).unwrap().unwrap();
    let s2 = joined(&s1, &ud);
    (s1, ud, s2)
}

/// spec/history.md §14 Undo: removing a key two writers put concurrently and undoing it re-adds the key as one
/// entry holding the joined value, in either join order.
#[test]
fn undo_remove_of_concurrent_key() {
    for (view, s, both) in concurrent_key() {
        let (s1, ud, s2) = commit_and_undo(&view, &s, PathOp { path: vec![], op: Op::Remove(Value::Str("k".into())) });
        assert_eq!(s1.read(), Some(Value::Map(Default::default())));
        let Fragment::Map(m) = &ud else { panic!("map") };
        assert_eq!(m.entries.keys().filter(|id| id.key() == Some(&Value::Str("k".into()))).count(), 1);
        assert_eq!(s2.read(), Some(both));
    }
}

/// §4.6, §5.6: an edit into a key with two live entries goes into those it touches; undoing it
/// restores what the key read before (the join of its entries), in either join order.
#[test]
fn undo_edit_of_concurrent_key() {
    for (view, s, both) in concurrent_key() {
        for field in [1, 2] {
            let path = vec![PathSeg::Key(Value::Str("k".into())), PathSeg::Field(field)];
            let (s1, _, s2) = commit_and_undo(&view, &s, PathOp { path, op: Op::Set(Value::Str("c".into())) });
            assert_ne!(s1.read(), Some(both.clone()));
            assert_eq!(s2.read(), Some(both.clone()), "field {field}");
        }
    }
}

/// §4.6, §5.6 Ops: under a key of two live records, an element inserted after the conflict sits
/// in both; deleting it writes into both, and undoing the delete re-inserts it once (one undo of
/// the key's joined writes, not one per record).
#[test]
fn undo_into_a_key_of_two_records() {
    let view = TyView(Ty::Map(Box::new(Ty::Register), Box::new(Ty::List(Box::new(Ty::Register)))));
    let key = Value::Int(0);
    let set = |v: Value| PathOp { path: vec![PathSeg::Key(key.clone())], op: Op::Set(v) };
    let write = |st: &Fragment, s: u8, t: u64, v: Value| wrote(st, s, t, &[set(v)], &view);
    let list = |xs: &[i64]| Value::List(xs.iter().map(|x| Value::Int(*x)).collect());
    let mut s = write(&Fragment::default(), 2, 1, list(&[1]));
    s.join(write(&Fragment::default(), 3, 2, list(&[2])));
    let Some(Value::Map(m)) = s.read() else { panic!("map") };
    let Some(Value::List(mut xs)) = m.get(&key).cloned() else { panic!("list") };
    let before = Value::List(xs.clone());
    xs.push(Value::Int(3));
    s.join(write(&s, 4, 3, Value::List(xs)));
    let read = s.read();
    let (s1, _, s2) = commit_and_undo(&view, &s, set(before));
    assert_ne!(s1.read(), read);
    assert_eq!(s2.read(), read);
}

/// A struct whose set, enum-payload set, list, text and counter fields start absent.
fn absent_spots() -> (TyView, Fragment) {
    let set = || Ty::Set(Box::new(Ty::Register));
    let inner = Ty::Struct([(1, Ty::Register), (2, set())].into_iter().collect());
    let cases = [(0, None), (1, Some(inner))].into_iter().collect();
    let ty = Ty::Struct(
        [(1, Ty::Register), (2, set()), (3, Ty::Enum(cases)), (4, Ty::List(Box::new(Ty::Register))), (5, Ty::Text), (6, Ty::Counter)].into_iter().collect(),
    );
    let view = TyView(ty);
    let mut w = Writer::new(ts(1 << 16), node(1), 1);
    let payload = Value::Map([(Value::Int(1), Value::Str("p".into()))].into_iter().collect());
    let v = Value::Map([(Value::Int(1), Value::Str("x".into())), (Value::Int(3), Value::Enum(1, Some(Box::new(payload))))].into_iter().collect());
    let s = create(&mut w, &view, &v).unwrap();
    assert_eq!(s.read(), Some(v));
    (view, s)
}

fn absent_spot_ops() -> Vec<(&'static str, PathOp)> {
    let one = || Value::Str("a".into());
    vec![
        ("struct field set", PathOp { path: vec![PathSeg::Field(2)], op: Op::Add(one()) }),
        ("enum payload set", PathOp { path: vec![PathSeg::Field(3), PathSeg::Case(1), PathSeg::Field(2)], op: Op::Add(one()) }),
        ("list", PathOp { path: vec![PathSeg::Field(4)], op: Op::Insert { at: 0, items: vec![one()] } }),
        ("text", PathOp { path: vec![PathSeg::Field(5)], op: Op::Insert { at: 0, items: vec![one()] } }),
        ("counter", PathOp { path: vec![PathSeg::Field(6)], op: Op::Inc(Value::Int(2)) }),
    ]
}

/// spec/history.md §14 (read as it did just before that commit): undoing the first write into a spot that did not exist makes
/// it absent again (a set, an enum payload's field, a list, a text, a counter).
#[test]
fn undo_makes_absent_again() {
    let (view, s) = absent_spots();
    for (name, op) in absent_spot_ops() {
        let (s1, ud, s2) = commit_and_undo(&view, &s, op);
        assert_ne!(s1.read(), s.read(), "{name}");
        assert_eq!(s2.read(), s.read(), "{name}: {ud:?}");
    }
}

/// spec/history.md §14 (read as it did just before that commit): another writer's different value written into the spot after
/// the undone commit made it (absent before), held when undoing, blocks the reset: only the undone
/// write goes.
#[test]
fn undo_absent_keeps_seen_other_write() {
    let (view, s) = absent_spots();
    let (node, other) = (node(1), node(2));
    for (name, op) in absent_spot_ops() {
        let mut op_b = op.clone();
        op_b.op = match op_b.op {
            Op::Add(_) => Op::Add(Value::Str("b".into())),
            Op::Insert { at, .. } => Op::Insert { at, items: vec![Value::Str("b".into())] },
            x => x,
        };
        let mut b = DeltaBuilder::new(&s, Writer::new(ts(5 << 16), node.clone(), 20));
        b.apply(&op, &view).unwrap();
        let (d1, range) = b.finish().unwrap();
        let s1 = joined(&s, &d1);
        let s2 = joined(&s1, &build(&s1, Writer::new(ts(6 << 16), other.clone(), 1), &[op_b], &view).unwrap().0);
        let u = Undone { delta: &d1, source: &node, range };
        let ud = undo(&mut Writer::new(ts(7 << 16), node.clone(), 40), &u, &s2, &s).unwrap();
        assert!(!ud.as_ref().is_some_and(Fragment::has_position_reset), "{name}: {ud:?}");
        let s3 = joined(&s2, &ud.unwrap_or_default());
        assert_ne!(s3.read(), s.read(), "{name}: the other's write stays");
    }
}

proptest! {
    /// `changes` (session splices, notes/listeners.md Text sessions): disjoint ascending stretches,
    /// applied in order they turn `a` into `b`, and the kept chars are a common subsequence.
    #[test]
    fn changes_rebuild_new(a in "[ab]{0,12}", b in "[ab]{0,12}") {
        let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
        let ch = crate::changes(&a, &b);
        let (mut out, mut i) = (Vec::new(), 0);
        for (o, n) in &ch {
            prop_assert!(o.start >= i && (!o.is_empty() || !n.is_empty()));
            out.extend_from_slice(&a[i..o.start]);
            out.extend_from_slice(&b[n.clone()]);
            i = o.end;
        }
        out.extend_from_slice(&a[i..]);
        prop_assert_eq!(out, b);
    }
}

/// notes/test-scale.md, Scale: a `set` of a whole map or set over one of n keys or elements
/// matches each new key or item against the stored ones it projects to, not against all of
/// them: stored keys and elements visited at n and 10n, rewriting every value and replacing
/// half of the items; the diff reaches the value.
#[test]
fn whole_collection_diff_is_linear() {
    let run = |n: i64| {
        let node = node(7);
        let map = |x: i64| Value::Map((0..n).map(|i| (Value::Int(i), Value::Int(i * x))).collect());
        let set = |off: i64| Value::Set((off..n + off).map(Value::Int).collect());
        let mut out = Vec::new();
        for (old, new) in [(map(1), map(2)), (set(0), set(n / 2))] {
            let mut w = Writer::new(ts(1 << 16), node.clone(), 1);
            let mut state = create(&mut w, &AnyView, &old).unwrap();
            let mut w = Writer::new(ts(2 << 16), node.clone(), w.range().hi);
            crate::ops::visited_probe();
            let d = diff(&mut w, Some(&state), &AnyView, &new).unwrap().unwrap();
            out.push(crate::ops::visited_probe() as u64);
            state.join(d);
            assert_eq!(state.read().as_ref(), Some(&new));
        }
        out
    };
    let (small, big) = (run(1000), run(10_000));
    for (i, what) in ["map", "set"].iter().enumerate() {
        assert!(big[i] <= 15 * small[i] + 15, "{what}: {} visited at n, {} at 10n", small[i], big[i]);
    }
}

/// §9: under a view projecting several stored keys to one key, a `set` of the map writes every
/// such stored key into its live records (§5.6 Ops: a register value into each) and removes
/// every live record of a stored key whose projection the value lacks; an opaque key is left
/// alone, and a key whose value is opaque.
#[test]
fn diff_writes_every_stored_key_of_a_projected_key() {
    /// Ints halved; 5 opaque.
    #[derive(Clone, Copy)]
    struct Halves;
    impl crate::view::View for Halves {
        fn encoding(&self) -> Option<crate::fragment::Encoding> {
            None
        }
        fn project<'a>(&self, v: &'a Value) -> Option<std::borrow::Cow<'a, Value>> {
            match v {
                Value::Int(5) => None,
                Value::Int(i) => Some(std::borrow::Cow::Owned(Value::Int(i / 2))),
                _ => Some(std::borrow::Cow::Borrowed(v)),
            }
        }
        fn field(&self, _: u64) -> Option<Self> {
            Some(Halves)
        }
        fn field_default(&self, _: u64) -> Option<Value> {
            None
        }
        fn case(&self, _: u64) -> Option<Self> {
            Some(Halves)
        }
        fn element(&self) -> Option<Self> {
            Some(Halves)
        }
        fn key(&self) -> Option<Self> {
            Some(Halves)
        }
    }
    let map = |ks: &[i64]| Value::Map(ks.iter().map(|&k| (Value::Int(k), if k == 6 { Value::Int(5) } else { Value::Str("old".into()) })).collect());
    // two sources create keys 0 and 2 concurrently: two live records each
    let mut state = Fragment::default();
    for (t, ks) in [(7u8, &[0, 1, 2, 5, 6][..]), (8, &[0, 2])] {
        let mut w = Writer::new(ts(1 << 16), node(t), 1);
        state.join(create(&mut w, &AnyView, &map(ks)).unwrap());
    }
    let Fragment::Map(m) = &state else { panic!("map") };
    // stored key of each record
    let key_of: std::collections::BTreeMap<Dot, Value> = m.entries.keys().map(|id| (id.dot.clone(), id.key().unwrap().clone())).collect();
    let mut w = Writer::new(ts(2 << 16), node(9), 1);
    let v = Value::Map([(Value::Int(0), Value::Str("new".into()))].into());
    let Some(Fragment::Map(d)) = diff(&mut w, Some(&state), &Halves, &v).unwrap() else { panic!("map delta") };
    // (stored key, record, written: true / removed: false); removals are keyless (§5.6)
    let got: Vec<(Value, Dot, bool)> = d.entries.iter().map(|(id, e)| (key_of[&id.dot].clone(), id.dot.clone(), e.frag.is_some())).collect();
    let records = |k: i64| key_of.iter().filter(move |(_, x)| **x == Value::Int(k)).map(|(d, _)| d.clone());
    let mut want: Vec<(Value, Dot, bool)> = records(0).map(|d| (Value::Int(0), d, true)).collect();
    want.extend(records(1).map(|d| (Value::Int(1), d, true)));
    want.extend(records(2).map(|d| (Value::Int(2), d, false)));
    let sort = |mut x: Vec<(Value, Dot, bool)>| {
        x.sort();
        x
    };
    assert_eq!((records(0).count(), records(2).count()), (2, 2));
    assert_eq!(sort(got), sort(want));
    // in this view it reads as set; one that types all sees what was left too
    state.join(Fragment::Map(d));
    let Some(Value::Map(all)) = state.read() else { panic!("map") };
    let new = Value::Str("new".into());
    let left = [(Value::Int(0), new.clone()), (Value::Int(1), new), (Value::Int(5), Value::Str("old".into())), (Value::Int(6), Value::Int(5))];
    assert_eq!(all.into_iter().collect::<Vec<_>>(), left);
}

/// §5.5: a removal, of a reference as of any value, resets the elements held alone: in any join
/// order an add its writer did not hold, before it or after, shows. Undoing it adds the value
/// back.
#[test]
fn a_removal_takes_what_its_writer_held() {
    let view = TyView(Ty::Set(Box::new(Ty::Register)));
    let writer = |n: u8, at: u64| Writer::new(ts(at << 16), node(n), 1);
    let one = |w: &mut Writer, op: Op, st: Option<&Fragment>| crate::ops::leaf(w, st, &view, &op, true).unwrap();
    for t in [Value::Weak(Tid::from_bytes([7; 24])), Value::Strong(Tid::from_bytes([7; 24])), Value::Int(1)] {
        let held = one(&mut writer(1, 1), Op::Add(t.clone()), None).unwrap();
        let unheld = one(&mut writer(2, 2), Op::Add(t.clone()), None).unwrap();
        let rm = one(&mut writer(3, 3), Op::Remove(t.clone()), Some(&held)).unwrap();
        assert!(one(&mut writer(3, 3), Op::Remove(t.clone()), None).is_none(), "nothing held: nothing written");
        let just_t = Some(Value::Set([t.clone()].into()));
        assert_eq!(joined(&held, &rm).read(), Some(Value::Set(Default::default())));
        for order in [[&held, &unheld, &rm], [&rm, &unheld, &held], [&unheld, &rm, &held]] {
            assert_eq!(order.into_iter().fold(Fragment::default(), |st, d| joined(&st, d)).read(), just_t, "an add not held shows");
        }
        let st = joined(&held, &rm);
        let u = undo(&mut writer(9, 9), &Undone { delta: &rm, source: &node(3), range: CounterRange { lo: 1, hi: 2 } }, &st, &held).unwrap().unwrap();
        assert_eq!(joined(&st, &u).read(), just_t, "undone");
    }
}

/// spec/crdt.md §5.2, §5.6 Live: `values` names every value a fragment holds, a bag's numbers and
/// the key of a record written into without its creation included; `each_value` names neither.
#[test]
fn values_and_each_value_differ_in_bags_and_uncreated_keys() {
    let ty = Ty::Struct([(1, Ty::Counter), (2, Ty::Map(Box::new(Ty::Register), Box::new(Ty::Register)))].into_iter().collect());
    let view = TyView(ty);
    let (k, x, y) = (Value::Str("k".into()), Value::Str("x".into()), Value::Str("y".into()));
    let write = |st: &Fragment, s: u8, t: u64, ops: &[PathOp]| wrote(st, s, t, ops, &view);
    let at_k = |v: &Value| PathOp { path: vec![PathSeg::Field(2), PathSeg::Key(k.clone())], op: Op::Set(v.clone()) };
    let st = write(&Fragment::default(), 1, 1, &[at_k(&x)]);
    // a write into the key's live record: no creation; and a counter increment
    let d = write(&st, 2, 2, &[at_k(&y), PathOp { path: vec![PathSeg::Field(1)], op: Op::Inc(Value::Int(5)) }]);
    let set = |f: &Fragment, all: bool| {
        let mut out = std::collections::BTreeSet::new();
        let mut add = |v: &Value| {
            out.insert(v.clone());
        };
        if all { f.values(&mut add) } else { f.each_value(&mut add) }
        out
    };
    assert_eq!(set(&d, true), [k.clone(), y.clone(), Value::Int(5)].into_iter().collect());
    assert_eq!(set(&d, false), [y.clone()].into_iter().collect());
    let s = joined(&st, &d);
    assert_eq!(set(&s, true), [k.clone(), y.clone(), Value::Int(5)].into_iter().collect());
    assert_eq!(set(&s, false), [k, y].into_iter().collect());
}

/// spec/crdt.md §5.4 (payload of a case that is not current): a path op into the payload of a case other
/// than the current one is refused at the writer; into the current case's it applies.
#[test]
fn a_path_into_a_case_not_current_is_refused() {
    let inner = || Ty::Struct([(1, Ty::Register)].into_iter().collect());
    let view = TyView(Ty::Enum([(1, Some(inner())), (2, Some(inner()))].into_iter().collect()));
    let payload = Value::Map([(Value::Int(1), Value::Str("p".into()))].into_iter().collect());
    let s = create(&mut Writer::new(ts(1 << 16), node(1), 1), &view, &Value::Enum(1, Some(Box::new(payload)))).unwrap();
    let into = |case| PathOp { path: vec![PathSeg::Case(case), PathSeg::Field(1)], op: Op::Set(Value::Str("q".into())) };
    let mut b = DeltaBuilder::new(&s, Writer::new(ts(2 << 16), node(1), 2));
    assert!(matches!(b.apply(&into(2), &view), Err(crate::Error::Mismatch("case is not current"))));
    assert!(b.apply(&into(1), &view).is_ok());
}
