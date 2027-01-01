//! Join laws on forged copies (spec/crdt.md §4.1, §7), where the model has no answer for `contains`
//! and `part_at`; on honest states they follow from `tests_model` (equality with a lawful model).

use crate::fragment::Fragment;
use crate::testutil::{joined, mapply, node, ostate, sink_no_seq, ts};
use crdt_model::r#gen::random_op;
use crdt_model::ops::{Ty, Writer as MWriter};
use crdt_model::stamp::Source as MSource;
use proptest::prelude::*;

/// The join laws on states holding copies of one write with differing payloads, and what the
/// crdt answers there that the model has no counterpart for (`contains`, `part_at`).
fn laws(s: &[Fragment]) {
    let (a, b, c) = (&s[0], &s[1], &s[2]);
    assert_eq!(joined(a, b), joined(b, a), "commutative");
    assert_eq!(joined(&joined(a, b), c), joined(a, &joined(b, c)), "associative");
    assert_eq!(joined(&joined(a, c), b), joined(&joined(c, b), a), "any order");
    assert_eq!(joined(a, a), a.clone(), "idempotent");
    assert_eq!(joined(&joined(a, b), b), joined(a, b), "absorbing");
    assert!(!joined(a, a).is_empty() || a.is_empty());
    // `contains` (judged on a piece at the other's positions): sound, and true for what a join
    // took in
    let ab = joined(a, b);
    for x in [a, b, c, &ab] {
        for y in [a, b, c, &ab] {
            // its soundness rests on this: the piece is below the whole
            assert_eq!(&joined(x, &x.part_at(y)), x, "a piece joins in unchanged");
            if crate::testutil::contains(x, y) {
                assert_eq!(&joined(x, y), x, "contains only what joins in unchanged");
            }
            // a sequence joins record by record, so its piece decides exactly
            if matches!(x, Fragment::Seq(_)) {
                assert_eq!(crate::testutil::contains(x, y), &joined(x, y) == x, "a sequence's piece judges as the whole");
            }
        }
        assert!(crate::testutil::contains(&ab, x) || x == c, "a join contains its parts");
    }
    // §4.3: the short-circuit presence equals the presence stamp's
    for x in [a, b, c, &joined(a, b)] {
        assert_eq!(x.present(), x.written().is_some(), "present");
    }
}

/// Three states whose writers 0 and 1 share one source and one clock but choose their ops
/// apart, so their writes are copies of one write (equal stamps) with differing payloads, as a
/// forged snapshot carries (spec/validity.md §2.4).
fn forged_states(seed: u64, types: &[Ty]) -> Vec<Fragment> {
    let mut r = crate::testutil::rng(seed | 1);
    let base = (r.below(5) as u64 + 1) << 16;
    let steps: Vec<u64> = (0..4).map(|k| ((r.below(3) as u64) << 16) + 1 + k).collect();
    let ms: Vec<_> = (0..3u8)
        .map(|i| {
            let ty = &types[usize::from(i) % types.len()];
            let mut ro = crate::testutil::rng(seed.wrapping_add(u64::from(i) + 7));
            let (src, t0) = if i < 2 { (1, base) } else { (2, base + 2) };
            let mut w = MWriter::new(MSource::session(src, 0), t0, 1);
            let mut st = None;
            for k in &steps {
                w.next_commit(w.ts + k);
                if let Some(d) = random_op(&mut ro, &mut w, ty, st.as_ref()) {
                    mapply(&mut st, d);
                }
            }
            st
        })
        .collect();
    ms.iter().map(ostate).collect()
}

/// §4.1 copy order: copies of one write with differing payloads join alike in every order (as the
/// model joins them: `tests_model`'s twins).
fn forged_laws(seed: u64, types: &[Ty]) {
    let s = forged_states(seed, types);
    laws(&s);
    for (i, j) in [(0, 1), (1, 0), (0, 2)] {
        // a placement cached before the join follows it as a fresh one reads (`drop_caches` is
        // debug-only)
        #[cfg(debug_assertions)]
        {
            let mut x = s[i].clone();
            let _ = x.read();
            x.join(s[j].clone());
            let mut y = x.clone();
            y.drop_caches();
            assert_eq!(x.read(), y.read(), "cached read {i} {j}");
        }
    }
}

proptest! {
    /// §4.1 copy order, every encoding, sequences included.
    #[test]
    fn forged_copies_join_alike(seed in any::<u64>()) {
        let list = Ty::List(Box::new(Ty::Register));
        let mut r = crate::testutil::rng(seed);
        let all = [Ty::Text, list, sink_no_seq()];
        let ty = all[r.below(all.len())].clone();
        forged_laws(seed, &[ty]);
    }

    /// §4.1 copy order across encodings at one position (§7: a text slot holds the register's
    /// embedding, and only the winning copy's; composites created empty meet with each slot's `W`).
    #[test]
    fn forged_copies_across_encodings(seed in any::<u64>()) {
        let reg = || Box::new(Ty::Register);
        let mut r = crate::testutil::rng(seed);
        let all = [Ty::Register, Ty::Text, Ty::Counter, Ty::Set(reg()), Ty::Map(reg(), reg()), Ty::List(reg()), sink_no_seq()];
        let pick: Vec<Ty> = (0..3).map(|_| all[r.below(all.len())].clone()).collect();
        forged_laws(seed, &pick);
    }

    /// §5.6: forged copies in maps of texts and lists.
    #[test]
    fn forged_copies_map_of_text(seed in any::<u64>()) {
        forged_laws(seed, &crate::tests_seq::map_of_text());
    }
}

/// Copies of one map entry (§5.6) under several keys, as forged snapshots carry them: random
/// records of one dot (`a`, `b`, `c`, each holding a write of one stamp, or a key-erased removal), with
/// differing payloads (`leaf`) and maybe a reset, `depth` maps deep (inner records of one dot
/// under their own keys). One encoding per level unless `slots` (§7: a register beside other
/// encodings at one position).
mod entry_copies {
    use crate::fragment::Fragment;
    use crate::testutil::{frag, joined, ostate, snapshot, source};
    use crdt_model::stamp::{Dot, Source, Stamp};
    use crdt_model::state::{Anchor, BagKind, Content, Elem, Entry, Frag, SeqElem};
    use crdt_model::value::Value;
    use std::collections::BTreeMap;

    fn st(src: u8, c: u64) -> Stamp {
        st_at(0, src, c)
    }

    /// `st` at a later time `dt`.
    fn st_at(dt: u64, src: u8, c: u64) -> Stamp {
        Stamp::new((1 << 16) + dt, Source::session(src, 0), c)
    }

    fn str(s: &str) -> Value {
        Value::Str(s.into())
    }

    /// Which dots expire, for the crdt and for the model.
    type Expiry<'a> = (&'a dyn Fn(&crate::stamp::Dot) -> bool, &'a dyn Fn(&Dot) -> bool);

    /// `check` of copies `ms` (two or three).
    fn laws(ms: &[Frag]) {
        let n = ms.len();
        let ps: Vec<Fragment> = ms.iter().map(frag).collect();
        let all = ps[1..].iter().fold(ps[0].clone(), |a, b| joined(&a, b));
        assert_eq!(all, ps[..n - 1].iter().rev().fold(ps[n - 1].clone(), |a, b| joined(&a, b)), "commutative");
        assert_eq!(joined(&all, &ps[0]), all, "absorbing");
        if n == 3 {
            for [a, b, c] in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
                assert_eq!(joined(&joined(&ps[a], &ps[b]), &ps[c]), all, "order {a} {b} {c}");
            }
            for [a, b, c] in [[0, 1, 2], [1, 0, 2], [2, 0, 1]] {
                assert_eq!(joined(&ps[a], &joined(&ps[b], &ps[c])), all, "associative {a} ({b} {c})");
            }
        }
        let model = ms[1..].iter().fold(ms[0].clone(), |mut a, b| {
            a.join(b.clone());
            a
        });
        assert_eq!(all, ostate(&Some(model.clone())), "the model's join");
        let w2 = source(&Source::session(2, 0));
        let exps: [Expiry; 5] = [
            (&|_| true, &|_| true),
            (&|d| d.ctr == 1, &|d| d.ctr == 1),
            (&|d| d.ctr == 2, &|d| d.ctr == 2),
            (&|d| d.ctr >= 5, &|d| d.ctr >= 5),
            (&|d| d.src == w2, &|d| d.source == Source::session(2, 0)),
        ];
        for (i, (e, me)) in exps.iter().enumerate() {
            // expiry and purge (§4.7) are un-merge: of each copy (§4.6), joined in either order
            let un = |x: &Fragment| {
                let mut y = x.clone();
                y.remove_writes(*e);
                y
            };
            let fwd = ps[1..].iter().fold(un(&ps[0]), |a, b| joined(&a, &un(b)));
            assert_eq!(fwd, ps[..n - 1].iter().rev().fold(un(&ps[n - 1]), |a, b| joined(&a, &un(b))), "un-merge {i}, commutative");
            let mu = ms.iter().map(|m| {
                let mut m = m.clone();
                m.unmerge(*me);
                m
            });
            let mu = mu.reduce(|mut a, b| {
                a.join(b);
                a
            });
            assert_eq!(fwd, ostate(&mu), "un-merge {i}, the model's");
        }
    }

    /// A nested entry is its dot whatever its record's key (§4.8 Which write): two copies of
    /// an outer entry under keys `b` and `a`, holding copies of one inner entry under `q` and `z`.
    /// Everything sits under the greatest outer key, as the join of the copies (inner key `z`).
    #[test]
    fn nested_entry_copies_sit_under_the_greatest_key() {
        let w = Frag::Register { reset: None, write: Some((st(2, 5), str("x"))) };
        let one = |k: &str, i: Frag, d: u64| {
            let e = Entry { reset: None, frag: Some(Box::new(i)), created: Some(st(1, d)) };
            Frag::Map { c: Default::default(), entries: BTreeMap::from([((Dot { source: Source::session(1, 0), ctr: d }, Some(str(k))), e)]) }
        };
        let a = frag(&one("b", one("q", w.clone(), 2), 1));
        let b = frag(&one("a", one("z", w, 2), 1));
        let want = osis_base::Value::Map(osis_base::ValueMap::from([(osis_base::Value::Str("b".into()), osis_base::Value::Map(osis_base::ValueMap::from([(osis_base::Value::Str("z".into()), osis_base::Value::Str("x".into()))])))]));
        assert_eq!(joined(&a, &b).read(), Some(want));
        assert_eq!(joined(&a, &b), joined(&b, &a));
    }

    /// §5.7 with §4.7: no creation prunes a flag. A forged embedded char's creation `a` above a
    /// delete `b` of its element beats it, and `b` stays held; expiry takes `a` whole and leaves
    /// `b`, and the read before expiry shows `a`'s char.
    #[test]
    fn creation_above_a_flag_holds_it_through_expiry() {
        let x = Dot { source: Source::session(1, 0), ctr: 5 };
        let d = Dot { source: Source::Derived(Box::new(x)), ctr: 1 };
        let one = |el: SeqElem| Frag::Seq { text: true, c: Default::default(), elems: BTreeMap::from([(d.clone(), el)]) };
        let a = one(SeqElem::new(Stamp { ts: (1 << 16) + 4, dot: d.clone() }, Anchor::Head, Content::Char('z')));
        let b = one(SeqElem::flag(st(2, 17), true, None));
        laws(&[a.clone(), b.clone()]);
        let (fa, fb) = (frag(&a), frag(&b));
        let ab = joined(&fa, &fb);
        assert_eq!(ab.read(), Some(osis_base::Value::Str("z".into())), "the creation beats the delete below it");
        // expiry of `a`'s commit: `b` alone, as at a node that never held `a`
        let mut gone = fa.clone();
        gone.remove_gone(&|_| true);
        assert_eq!(joined(&gone, &fb), fb, "the delete stays, alone");
    }

    /// §3.2 Content, §3.3, §5.7: a creation run whose stamps straddle its flag write (a
    /// delete of elements 1-4 stamped at element 2's creation): elements 1-2 are deleted (their
    /// chars never carried), 3-4 beat the delete and carry theirs, held whole or as range
    /// records (chars gone). The snapshot reads as the model's and decodes back.
    #[test]
    fn creation_run_straddling_its_flag_round_trips() {
        let src = Source::session(1, 0);
        let dot = |c: u64| Dot { source: src.clone(), ctr: c };
        let flag = Some((st(1, 2), true));
        for chars in [true, false] {
            let elems = (1..=4u64)
                .map(|c| {
                    let anchor = if c == 1 { Anchor::Head } else { Anchor::Dot(dot(c - 1)) };
                    let ch = if chars && c > 2 { Content::Char(char::from(b'a' + c as u8)) } else { Content::None };
                    let mut el = SeqElem::new(st(1, c), anchor, ch);
                    el.deleted = flag.clone();
                    (dot(c), el)
                })
                .collect();
            let m = Frag::Seq { text: true, c: Default::default(), elems };
            let f = frag(&m);
            assert_eq!(f.read(), Some(osis_base::Value::Str(if chars { "de" } else { "" }.into())));
            let back = crate::testutil::snapshot_reads_as_the_model(&snapshot_bytes(&f), &m, &[]).unwrap();
            assert_eq!(back.fragment, f, "round trip");
            assert_eq!(joined(&back.fragment, &f), f);
        }
    }

    /// As above, the straddle met by join: the creation chain (chars gone: one range record) and
    /// the flag write (one range record) arrive apart, in either order, and the joined state
    /// reads as the model's (`seq::flag_cut`: a record on one side of its flag).
    #[test]
    fn creation_run_meeting_its_flag_in_a_join_reads_as_the_model() {
        let src = Source::session(1, 0);
        let dot = |c: u64| Dot { source: src.clone(), ctr: c };
        let seq = |f: &dyn Fn(u64) -> SeqElem| Frag::Seq { text: true, c: Default::default(), elems: (1..=4u64).map(|c| (dot(c), f(c))).collect() };
        let created = seq(&|c| SeqElem::new(st(1, c), if c == 1 { Anchor::Head } else { Anchor::Dot(dot(c - 1)) }, Content::None));
        let flags = seq(&|_| SeqElem::flag(st(1, 2), true, None));
        let mut both = created.clone();
        both.join(flags.clone());
        let (fc, ff) = (frag(&created), frag(&flags));
        for f in [joined(&fc, &ff), joined(&ff, &fc)] {
            let back = crate::testutil::snapshot_reads_as_the_model(&snapshot_bytes(&f), &both, &[]).unwrap();
            assert_eq!(back.fragment, f, "round trip");
        }
    }

    fn snapshot_bytes(f: &Fragment) -> Vec<u8> {
        let s = crate::wire::Snapshot { nonce: [3; 16], ..snapshot(f) };
        crate::codec::encode_snapshot(&s, &crate::testutil::snap_cx(), None).unwrap()
    }

    /// A slot's copy of the register's write is the embedding of the register's winning copy
    /// (§7): a forged counter contribution copying `w` with a greater value (§4.1 copy order)
    /// goes, joined with `w` at one position or in two records of one entry.
    #[test]
    fn slot_copy_of_the_register_write_is_its_embedding() {
        let d = Dot { source: Source::session(1, 0), ctr: 1 };
        let w = Frag::Register { reset: None, write: Some((st(1, 5), Value::Int(1))) };
        let reg = Frag::Register { reset: None, write: Some((st(1, 5), Value::Int(7))) };
        let forged = Frag::Bag { kind: BagKind::Counter, c: Default::default(), elems: BTreeMap::from([(Dot { source: Source::session(1, 0), ctr: 5 }, Elem { reset: None, frag: Some(Box::new(reg)) })]) };
        assert_eq!(joined(&frag(&forged), &frag(&w)), frag(&w));
        assert_eq!(joined(&frag(&w), &frag(&forged)), frag(&w));
        let rec = |k: &str, f: &Frag| Frag::Map { c: Default::default(), entries: BTreeMap::from([((d.clone(), Some(str(k))), Entry { reset: None, frag: Some(Box::new(f.clone())), created: Some(st(1, 1)) })]) };
        laws(&[rec("a", &forged), rec("b", &w)]);
    }

    /// Copies of the register write `s` in a slot are told by stamp (§7): a bag contribution or
    /// an embedded char's creation under a later stamp of `s.dot` is a write of its own, so it
    /// outlives a greater register write `g` that beats `s` in every arrival order (fitting it
    /// to `s` would drop it only where `s` came before `g`).
    #[test]
    fn slot_copies_of_the_register_write_are_told_by_stamp() {
        let s = Frag::Register { reset: None, write: Some((st(1, 5), str("a"))) };
        let g = Frag::Register { reset: None, write: Some((st_at(2, 2, 6), Value::Int(2))) };
        let bag = Frag::Bag { kind: BagKind::Counter, c: Default::default(), elems: BTreeMap::from([(Dot { source: Source::session(1, 0), ctr: 5 }, Elem { reset: None, frag: Some(Box::new(Frag::Register { reset: None, write: Some((st_at(4, 1, 5), Value::Int(7))) })) })]) };
        let d = Dot { source: Source::Derived(Box::new(Dot { source: Source::session(1, 0), ctr: 5 })), ctr: 1 };
        let el = SeqElem::new(Stamp { ts: (1 << 16) + 4, dot: d.clone() }, Anchor::Head, Content::Char('z'));
        let text = Frag::Seq { text: true, c: Default::default(), elems: BTreeMap::from([(d, el)]) };
        for forged in [bag, text] {
            laws(&[s.clone(), forged.clone(), g.clone()]);
            assert_ne!(joined(&frag(&forged), &frag(&g)), frag(&g), "the forged write stays");
        }
    }

    /// A slot's embedding of the register is the register write's (§7), so it sits in the
    /// record holding that write (§5.6): record `a` holds writer 2's enum case and `b` writer
    /// 1's register write `w`, joined with a copy holding `w` under `a`. `w` sits under `b`, and
    /// its embedded reset does not stay in `a`'s enum slot (as a reset of its own it outlived the
    /// expiry of writer 2's case, which moves the case and leaves `w` alone).
    #[test]
    fn slot_embedding_sits_with_its_register_write() {
        let d = Dot { source: Source::session(1, 0), ctr: 1 };
        let w = Frag::Register { reset: None, write: Some((st(1, 5), str("x"))) };
        let case = Frag::Enum { c: Default::default(), case: Some((st(2, 25), 1)), payloads: BTreeMap::new() };
        let rec = |f: Frag, created: bool| Entry { reset: None, frag: Some(Box::new(f)), created: created.then(|| st(1, 1)) };
        let one = Frag::Map { c: Default::default(), entries: BTreeMap::from([((d.clone(), Some(str("a"))), rec(case, true)), ((d.clone(), Some(str("b"))), rec(w.clone(), false))]) };
        let two = Frag::Map { c: Default::default(), entries: BTreeMap::from([((d, Some(str("a"))), rec(w, false))]) };
        laws(&[one, two]);
    }
}

/// Nested map entries `(dot i, key)`, each holding the next and, beside it, what `beside` gives: `beside`'s record of the
/// same dot, under another key.
fn chain(depth: u64, w: &crate::ops::Writer, key: i64, beside: &dyn Fn(u64) -> Option<Fragment>) -> Fragment {
    use crate::fragment::{Eid, Entry, Map, RegWrite, Register};
    let mut f = Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: w.delta_stamp(), value: osis_base::Value::Int(key) }) });
    for i in (1..=depth).rev() {
        let rec = |k: i64, x: Fragment| (Eid::new(crate::Dot::new(node(2), i), Some(osis_base::Value::Int(k))), Entry { reset: None, frag: Some(Box::new(x)), created: None });
        let more = beside(i).map(|x| rec(key + 1, x));
        f = Fragment::Map(Map::new(Default::default(), std::iter::once(rec(key, f)).chain(more).collect()));
    }
    f
}

/// §5.6, §3.3 Depth: what a join costs follows what is held, not two to the depth of the maps nested: records of one
/// dot under two keys, at each of as many levels as a value may have, hold nobody up. Beside each level's deep
/// record stands a small one of another dot's writes, of another encoding, or a whole chain of the same dots. (Doubling
/// with each level it would run for years.)
#[test]
fn records_of_one_dot_at_every_level_join_in_bounds() {
    let depth = 60;
    let w = crate::ops::Writer::new(ts(5 << 16), node(1), 1);
    let tomb = |i: u64| Fragment::Map(crate::fragment::Map::new(Default::default(), [(crate::fragment::Eid::erased(crate::Dot::new(node(3), i)), crate::fragment::Entry::tomb(&w.delta_stamp()))].into()));
    let another_dot = |i: u64| Some(tomb(i));
    let another_encoding = |i: u64| (i < depth).then(|| chain(0, &w, 7, &|_| None));
    type Beside<'a> = &'a dyn Fn(u64) -> Option<Fragment>;
    let cases: [(&str, Beside<'_>); 3] = [("another dot", &another_dot), ("another encoding", &another_encoding), ("none", &|_| None)];
    let cx = crate::testutil::ctx_of(&w);
    for (what, beside) in cases {
        let d = chain(depth, &w, 0, beside);
        let bytes = crate::encode_delta(&crate::Delta { nonce: [0; 16], fragment: d.clone() }, &cx, None).unwrap();
        assert!(bytes.len() < 8192);
        let got = crate::decode_delta(&bytes, &cx, &mut crate::Interner::new(), None).unwrap().fragment;
        let w2 = crate::ops::Writer::new(ts(6 << 16), node(4), 1);
        // another's writes into the same dots, under a third key
        let other = chain(depth, &w2, 5, &|_| None);
        let (mut a, mut b) = (got.clone(), other.clone());
        a.join(other);
        b.join(got);
        assert_eq!(a, b, "{what}");
        assert_eq!(a.winners(), b.winners(), "{what}");
    }
}
