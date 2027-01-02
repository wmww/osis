//! Undo and redo of whole commits over nested values of every encoding (spec/history.md §14).

use crate::delta::DeltaBuilder;
use crate::fragment::Fragment;
use crate::ops::{Op, PathOp, PathSeg, Writer};
use crate::testutil::{TyView, build, joined, mapply, node, ostate, ts, value};
use crate::undo::{Undone, undo};
use crdt_model::r#gen::{Rng, random_text, random_value, seed_at};
use crdt_model::ops::Ty;
use osis_base::Value;

/// A random op somewhere in a value of `ty` reading `v`: into what it holds where it can, at any depth.
fn random_op_in(r: &mut Rng, ty: &Ty, v: Option<&Value>, depth: u32) -> PathOp {
    let deeper = |seg: PathSeg, mut op: PathOp| {
        op.path.insert(0, seg);
        op
    };
    let fresh = |r: &mut Rng, ty: &Ty| value(&random_value(r, ty, depth.max(1)));
    let here = |op: Op| PathOp { path: vec![], op };
    if v.is_none() || r.chance(1, 8) {
        let x = fresh(r, ty);
        return here(if r.chance(1, 3) { Op::Replace(x) } else { Op::Set(x) });
    }
    match (ty, v) {
        (Ty::Struct(fs), Some(Value::Map(m))) => {
            let ids: Vec<_> = fs.keys().filter(|id| m.contains_key(&Value::Int(**id as i64))).collect();
            if ids.is_empty() {
                return here(Op::Set(fresh(r, ty)));
            }
            let id = *ids[r.below(ids.len())];
            deeper(PathSeg::Field(id), random_op_in(r, &fs[&id], m.get(&Value::Int(id as i64)), depth + 1))
        }
        (Ty::Enum(cs), Some(Value::Enum(id, Some(p)))) if r.chance(2, 3) => deeper(PathSeg::Case(*id), random_op_in(r, cs[id].as_ref().unwrap(), Some(p), depth + 1)),
        (Ty::Counter | Ty::Max | Ty::Min, _) if r.chance(2, 3) => here(Op::Inc(Value::Int(r.below(9) as i64 - 4))),
        (Ty::Set(et), Some(Value::Set(s))) => match r.below(3) {
            0 if !s.is_empty() => here(Op::Remove(s.iter().nth(r.below(s.len())).unwrap().clone())),
            _ => here(Op::Add(fresh(r, et))),
        },
        (Ty::Map(kt, vt), Some(Value::Map(m))) => {
            let held = (!m.is_empty()).then(|| m.iter().nth(r.below(m.len())).unwrap());
            match (r.below(4), held) {
                (0, Some((k, _))) => here(Op::Remove(k.clone())),
                (1 | 2, Some((k, x))) => deeper(PathSeg::Key(k.clone()), random_op_in(r, vt, Some(x), depth + 1)),
                _ => deeper(PathSeg::Key(fresh(r, kt)), here(Op::Set(fresh(r, vt)))),
            }
        }
        (Ty::List(_) | Ty::Text, Some(x)) => {
            let n = match x {
                Value::List(l) => l.len(),
                Value::Str(s) => s.chars().count(),
                _ => unreachable!(),
            };
            let (at, len) = (r.below(n), 1 + r.below(2));
            let items = |r: &mut Rng| match ty {
                Ty::List(et) => vec![fresh(r, et)],
                _ => vec![Value::Str(random_text(r, 3) + "z")],
            };
            match (r.below(5), ty, x) {
                (0, ..) if at + len <= n => here(Op::Delete { at, len }),
                (1, ..) if at + len <= n => here(Op::Move { at, len, to: r.below(n - len + 1) }),
                (2 | 3, Ty::List(et), Value::List(l)) if n > 0 => deeper(PathSeg::Index(at), random_op_in(r, et, l.get(at), depth + 1)),
                _ => here(Op::Insert { at: r.below(n + 1), items: items(r) }),
            }
        }
        _ => here(Op::Set(fresh(r, ty))),
    }
}

/// Types nesting every encoding in every collection.
fn nested_types() -> Vec<Ty> {
    let b = |t: Ty| Box::new(t);
    let st = |ts: Vec<Ty>| Ty::Struct(ts.into_iter().enumerate().map(|(i, t)| (i as u64 + 1, t)).collect());
    let set = Ty::Set(b(Ty::Register));
    let case = Ty::Enum([(0, None), (1, Some(Ty::Text)), (2, Some(Ty::List(b(Ty::Register))))].into_iter().collect());
    vec![
        crdt_model::r#gen::kitchen_sink(),
        Ty::Map(b(Ty::Register), b(Ty::List(b(Ty::Text)))),
        Ty::List(b(st(vec![Ty::Text, set.clone(), Ty::Counter, case.clone()]))),
        Ty::List(b(Ty::List(b(Ty::Register)))),
        Ty::Map(b(Ty::Register), b(Ty::Map(b(Ty::Register), b(case)))),
        st(vec![Ty::List(b(set)), Ty::Map(b(Ty::Register), b(Ty::Counter))]),
        Ty::Text,
    ]
}

/// Whether every position `f` writes is in the encoding its type has. The undo is told no type: it makes again what was there.
fn typed(f: &Fragment, view: &TyView) -> bool {
    use crate::view::View;
    let all = |mut it: &mut dyn Iterator<Item = (Option<TyView>, &Fragment)>| (&mut it).all(|(v, f)| v.is_some_and(|v| typed(f, &v)));
    f.is_empty() || view.encoding().is_none_or(|e| e == f.encoding())
        && match f {
            Fragment::Struct(s) => all(&mut s.fields.iter().map(|(id, f)| (view.field(*id), f))),
            Fragment::Enum(e) => all(&mut e.payloads.iter().map(|(id, f)| (view.case(*id), f))),
            Fragment::Map(m) => all(&mut m.entries.values().filter_map(|e| Some((view.element(), e.frag.as_deref()?)))),
            Fragment::Seq(x) => all(&mut x.elems().values().filter_map(|e| if let crate::seq::SeqContent::Frag(f) = &e.content { Some((view.element(), &**f)) } else { None })),
            _ => true,
        }
}

/// The undo of `u`, its range, and the state after it.
fn undone(s: &Fragment, before: &Fragment, u: &Undone, t: u64, view: &TyView) -> (Fragment, crate::stamp::CounterRange, Fragment) {
    let mut w = Writer::new(ts(t << 16), u.source.clone(), u.range.hi);
    let d = undo(&mut w, u, s, before).unwrap().unwrap_or_default();
    assert!(crate::undo::restores(u) || w.copied().is_empty());
    assert!(typed(&d, view), "the undo writes another encoding than the type's: {d:?}");
    let after = joined(s, &d);
    (d, w.range(), after)
}

/// Takes out of `got`, of `ty`, each struct's plain fields that `want` lacks: the first write of one is not undone
/// (issues/undo-keeps-a-first-field.md).
fn without_first_fields(ty: &Ty, got: &mut Value, want: &Value) {
    match (ty, got, want) {
        (Ty::Struct(fs), Value::Map(g), Value::Map(w)) => {
            for (id, t) in fs {
                let k = Value::Int(*id as i64);
                match (g.get_mut(&k), w.get(&k)) {
                    (Some(g), Some(w)) => without_first_fields(t, g, w),
                    (Some(_), None) if *t == Ty::Register => drop(g.remove(&k)),
                    _ => {}
                }
            }
        }
        (Ty::Enum(cs), Value::Enum(i, Some(g)), Value::Enum(j, Some(w))) if i == j => {
            if let Some(t) = &cs[i] {
                without_first_fields(t, g, w);
            }
        }
        (Ty::Map(_, t), Value::Map(g), Value::Map(w)) => g.iter_mut().for_each(|(k, g)| {
            if let Some(w) = w.get(k) {
                without_first_fields(t, g, w);
            }
        }),
        (Ty::List(t), Value::List(g), Value::List(w)) => g.iter_mut().zip(w).for_each(|(g, w)| without_first_fields(t, g, w)),
        _ => {}
    }
}

/// spec/history.md §14: on a state several writers made, the undo of a commit of up to three ops anywhere in it reads as
/// before the commit, and its undo as after; an undo that restores nothing by its writes' kinds copies nothing back.
#[test]
fn undo_and_redo_restore_the_read() {
    let mut ran = 0;
    for seed in 0..1000u64 {
        let mut r = crate::testutil::rng(seed_at(&[seed]));
        let tys = nested_types();
        let ty = tys[r.below(tys.len())].clone();
        let view = TyView(ty.clone());
        let n = 1 + r.below(3);
        let mut ms = None;
        for c in crate::testutil::history_honest(&mut r, std::slice::from_ref(&ty), n, 3) {
            mapply(&mut ms, c.delta);
        }
        let s0 = ostate(&ms);
        let me = node(9);
        let mut b = DeltaBuilder::new(&s0, Writer::new(ts(1000 << 16), me.clone(), 1));
        for _ in 0..1 + r.below(3) {
            // (one that does not fit what stands there writes nothing)
            let _ = b.apply(&random_op_in(&mut r, &ty, b.view().read().as_ref(), 0), &view);
        }
        let Some((d, range)) = b.finish() else { continue };
        let s1 = joined(&s0, &d);
        let (ud, r2, s2) = undone(&s1, &s0, &Undone { delta: &d, source: &me, range }, 1001, &view);
        let (mut got, want) = (s2.read(), s0.read());
        if let (Some(g), Some(w)) = (&mut got, &want) {
            without_first_fields(&ty, g, w);
        }
        assert_eq!(got, want, "undone: {d:?}");
        let (_, _, s3) = undone(&s2, &s1, &Undone { delta: &ud, source: &me, range: r2 }, 1002, &view);
        assert_eq!(s3.read(), s1.read(), "redone: {ud:?}");
        ran += 1;
    }
    assert!(ran > 950, "{ran}");
}

/// spec/crdt.md §6.2: an element whose latest move another's crossed stands where an earlier write put it, and the undo of a
/// move of it puts it back there.
#[test]
fn undoing_a_move_gives_back_the_place_read() {
    let view = TyView(Ty::Text);
    let op = |op: Op| PathOp { path: vec![], op };
    let by = |s: &Fragment, n: u8, t: u64, o: Op| build(s, Writer::new(ts(t << 16), node(n), 1), &[op(o)], &view).unwrap();
    let base = by(&Fragment::default(), 1, 1, Op::Set(Value::Str("abcd".into()))).0;
    // `a` goes after `d` while `d` goes after `a`
    let (x, y) = (by(&base, 2, 2, Op::Move { at: 0, len: 1, to: 3 }).0, by(&base, 3, 3, Op::Move { at: 3, len: 1, to: 1 }).0);
    let s0 = joined(&joined(&base, &x), &y);
    let Some(Value::Str(read)) = s0.read() else { panic!("text") };
    for at in 0..4 {
        for to in 0..4 {
            let Some((d, range)) = crate::testutil::build(&s0, Writer::new(ts(5 << 16), node(4), 1), &[op(Op::Move { at, len: 1, to })], &view) else { continue };
            let (_, _, s2) = undone(&joined(&s0, &d), &s0, &Undone { delta: &d, source: &node(4), range }, 6, &view);
            assert_eq!(s2.read(), Some(Value::Str(read.clone())), "{at} to {to}");
        }
    }
}

/// An enum removed while another edited its payload: it holds the edit, and with no case reads absent (spec/crdt.md §5.4).
fn caseless(view: &TyView) -> Fragment {
    let (a, b) = (node(1), node(2));
    let op = |path: Vec<PathSeg>, op: Op| PathOp { path, op };
    let mut s = build(&Fragment::default(), Writer::new(ts(1 << 16), a.clone(), 1), &[op(vec![], Op::Set(Value::Enum(1, Some(Box::new(Value::Int(1))))))], view).unwrap().0;
    let edit = build(&s, Writer::new(ts(3 << 16), b, 1), &[op(vec![PathSeg::Case(1)], Op::Set(Value::Int(2)))], view).unwrap().0;
    s.join(crate::ops::remove(&Writer::new(ts(2 << 16), a, 9), crate::Encoding::Enum).unwrap());
    s.join(edit);
    assert!(s.present() && s.read().is_none());
    s
}

/// spec/history.md §14: a position that read absent before the undone commit, though it held another's hidden write, reads
/// absent again.
#[test]
fn undo_makes_what_read_absent_absent_again() {
    let view = TyView(Ty::Enum([(1, Some(Ty::Register))].into()));
    let s0 = caseless(&view);
    let me = node(3);
    let (d, range) = build(&s0, Writer::new(ts(5 << 16), me.clone(), 1), &[PathOp { path: vec![], op: Op::Set(Value::Enum(1, Some(Box::new(Value::Int(4))))) }], &view).unwrap();
    let (_, _, s2) = undone(&joined(&s0, &d), &s0, &Undone { delta: &d, source: &me, range }, 6, &view);
    assert_eq!(s2.read(), None);
}

/// spec/crdt.md §5.7 Live: a list element whose content reads absent has no index, as it has no place in the read: a delete
/// by index takes the element the read shows there.
#[test]
fn an_element_reading_absent_has_no_index() {
    let case = Ty::Enum([(1, Some(Ty::Register))].into());
    let view = TyView(Ty::List(Box::new(case.clone())));
    let e = |i: i64| Value::Enum(1, Some(Box::new(Value::Int(i))));
    let set = PathOp { path: vec![], op: Op::Set(Value::List(vec![e(1), e(2)])) };
    let mut s = build(&Fragment::default(), Writer::new(ts(1 << 16), node(1), 1), &[set], &view).unwrap().0;
    let first = s.visible_range(0..1).unwrap().remove(0);
    let Fragment::Seq(q) = &mut s else { panic!("list") };
    q.elems_mut().get_mut(&first).unwrap().content = crate::SeqContent::Frag(Box::new(caseless(&TyView(case))));
    assert_eq!(s.read(), Some(Value::List(vec![e(2)])));
    let d = build(&s, Writer::new(ts(9 << 16), node(2), 1), &[PathOp { path: vec![], op: Op::Delete { at: 0, len: 1 } }], &view).unwrap().0;
    assert_eq!(joined(&s, &d).read(), Some(Value::List(vec![])));
}

// §7, spec/history.md §14: a value written over one of another shape comes back when that is undone, also where one commit wrote into an entry
// and beside it, and the other again when it is redone.
#[test]
fn a_value_of_another_shape_comes_back() {
    use crate::testutil::wrote;
    use crate::{AnyView, stamp::CounterRange};
    let (x, k) = (|| Value::Str("x".into()), || Value::Str("k".into()));
    let map = |v: Value| Value::Map([(k(), v)].into());
    let shapes = [x(), Value::Set([x()].into()), Value::Enum(1, Some(Box::new(Value::Int(1)))), Value::List(vec![x()]), map(Value::Int(0))];
    let set = |v: &Value| PathOp { path: vec![], op: Op::Set(v.clone()) };
    let at = |op: Op| PathOp { path: vec![PathSeg::Key(k())], op };
    for (was, new) in shapes.iter().flat_map(|a| shapes.iter().map(move |b| (a, b))) {
        let inside = vec![at(Op::Set(new.clone())), at(Op::Put(new.clone()))];
        for (was, ops) in [(was.clone(), vec![set(new)]), (map(was.clone()), vec![at(Op::Set(new.clone()))]), (map(was.clone()), inside)] {
            let before = joined(&Fragment::default(), &wrote(&Fragment::default(), 1, 1, &[set(&was)], &AnyView));
            let (d, range) = build(&before, Writer::new(ts(2 << 16), node(2), 1), &ops, &AnyView).unwrap_or((Fragment::default(), CounterRange { lo: 1, hi: 1 }));
            let now = joined(&before, &d);
            let back = |state: &Fragment, before: &Fragment, d: &Fragment, by: u8, range: CounterRange| {
                let mut w = Writer::new(ts((range.hi + 2) << 16), node(3), range.hi);
                let u = undo(&mut w, &Undone { delta: d, source: &node(by), range }, state, before).unwrap().unwrap_or_default();
                (joined(state, &u), u, w.range())
            };
            let (undone, u, r) = back(&now, &before, &d, 2, range);
            assert_eq!(undone.read(), Some(was.clone()), "{ops:?}");
            // (issues/redo-of-two-writes-at-a-key.md)
            if ops.len() == 1 {
                assert_eq!(back(&undone, &now, &u, 3, r).0.read(), now.read(), "{ops:?} on {was:?}, redone");
            }
        }
    }
}
