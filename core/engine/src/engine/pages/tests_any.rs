//! Any writes, joined in any order into a state kept in pages, leave what they leave joined in memory (spec/crdt.md §8): with what
//! each join loaded kept for the next, or some of it.

use super::*;
use crate::apply::atomic::join_into_state;
use crate::engine::{Engine, Owned, Tx, blobs};
use osis_base::{ActorId, ManualClock, Time, Ts};
use osis_crdt::{DeltaBuilder, Op, PageParams, PathOp, PathSeg, Source, View, Writer, create};
use osis_store::{BlobArea, MemoryBackend, MemoryRoot, Store, StoreConfig};
use std::borrow::Cow;
use std::sync::Arc;

/// What a position holds: values by their kind, or texts at the root, in a map or in a list.
#[derive(Clone, Copy, Debug)]
enum Of {
    Any,
    Text,
    Map(&'static Of),
    List(&'static Of),
}

impl View for Of {
    fn encoding(&self) -> Option<Encoding> {
        match self {
            Of::Any => None,
            Of::Text => Some(Encoding::Text),
            Of::Map(_) => Some(Encoding::Map),
            Of::List(_) => Some(Encoding::List),
        }
    }
    fn project<'a>(&self, v: &'a Value) -> Option<Cow<'a, Value>> {
        Some(Cow::Borrowed(v))
    }
    fn field(&self, _: u64) -> Option<Of> {
        Some(Of::Any)
    }
    fn field_default(&self, _: u64) -> Option<Value> {
        None
    }
    fn case(&self, _: u64) -> Option<Of> {
        Some(Of::Any)
    }
    fn element(&self) -> Option<Of> {
        Some(if let Of::Map(x) | Of::List(x) = self { **x } else { Of::Any })
    }
    fn key(&self) -> Option<Of> {
        Some(Of::Any)
    }
}

struct Writes<'p> {
    pick: &'p mut dyn FnMut(usize) -> usize,
}

impl Writes<'_> {
    fn key(&mut self) -> Value {
        Value::Str(["a", "b", "c", "d", "e", "f"][(self.pick)(6)].into())
    }
    fn text(&mut self) -> Value {
        Value::Str((0..1 + (self.pick)(6)).map(|_| ['x', 'y', 'z'][(self.pick)(3)]).collect())
    }
    fn value(&mut self, of: Of, room: usize) -> Value {
        let n = [0, 1, 2, 4, 6][(self.pick)(5)];
        match of {
            Of::Text => self.text(),
            Of::Map(x) => Value::Map((0..n).map(|_| (self.key(), self.value(*x, 0))).collect()),
            Of::List(x) => Value::List((0..n).map(|_| self.value(*x, 0)).collect()),
            Of::Any => match (self.pick)(if room == 0 { 2 } else { 12 }) {
                0..3 => Value::Int((self.pick)(3) as i64),
                3..7 => Value::Map((0..n).map(|_| (self.key(), self.value(of, room - 1))).collect()),
                7 | 8 => Value::Set((0..n).map(|_| self.key()).collect()),
                9 => Value::Enum((self.pick)(2) as u64, Some(Box::new(self.value(of, room - 1)))),
                _ => Value::List((0..n).map(|_| self.value(of, room - 1)).collect()),
            },
        }
    }
    fn op(&mut self, v: Option<&Value>, mut of: Of) -> PathOp {
        let (mut path, mut at) = (Vec::new(), v);
        while (self.pick)(5) > 1 {
            match at {
                Some(Value::Map(m)) => {
                    let k = if m.is_empty() || (self.pick)(4) == 0 { self.key() } else { m.keys().nth((self.pick)(m.len())).unwrap().clone() };
                    at = m.get(&k);
                    path.push(PathSeg::Key(k));
                }
                Some(Value::List(x)) if !x.is_empty() => {
                    let i = (self.pick)(x.len());
                    at = x.get(i);
                    path.push(PathSeg::Index(i));
                }
                Some(Value::Enum(c, Some(x))) => {
                    at = Some(x);
                    path.push(PathSeg::Case(*c));
                }
                _ => break,
            }
            of = of.element().unwrap();
        }
        let room = 3_usize.saturating_sub(path.len());
        let n = match at {
            Some(Value::List(x)) => x.len(),
            Some(Value::Str(x)) if matches!(of, Of::Text) => x.len(),
            _ => usize::MAX,
        };
        let op = match (at, (self.pick)(12)) {
            (_, 0) if path.is_empty() => Op::RemoveAspect,
            (_, 1) => Op::Replace(self.value(of, room)),
            (_, 2) if matches!(path.last(), Some(PathSeg::Key(_))) => Op::Put(self.value(of, room)),
            (Some(Value::Map(m)), 3..6) if !m.is_empty() => Op::Remove(m.keys().nth((self.pick)(m.len())).unwrap().clone()),
            (Some(Value::Set(m)), 3..6) if !m.is_empty() => Op::Remove(m.iter().nth((self.pick)(m.len())).unwrap().clone()),
            (Some(Value::Set(_)), _) => Op::Add(self.key()),
            (Some(_), 3..6) if n < usize::MAX && n > 0 => {
                let at = (self.pick)(n);
                Op::Delete { at, len: 1 + (self.pick)(n - at) }
            }
            (Some(_), 6) if n < usize::MAX && n > 1 => {
                let at = (self.pick)(n - 1);
                let len = 1 + (self.pick)((n - at - 1).max(1));
                Op::Move { at, len, to: (self.pick)(n - len + 1) }
            }
            (Some(_), 7..) if n < usize::MAX => Op::Insert { at: (self.pick)(n + 1), items: (0..1 + (self.pick)(3)).map(|_| self.value(of.element().filter(|_| !matches!(of, Of::Text)).unwrap_or(of), room.saturating_sub(1))).collect() },
            _ => Op::Set(self.value(of, room)),
        };
        PathOp { path, op }
    }
}

fn source(n: u8) -> Source {
    Source::session(osis_crdt::Session { author: ActorId::from_bytes([n; 32]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] })
}

fn engine() -> Engine {
    let rng = || osis_crypto::SeededRng::from_u64(0);
    let [store, blobs] = Store::create_parts(Box::new(MemoryBackend::new()), Box::new(MemoryRoot::new()), StoreConfig::default(), &mut rng()).unwrap();
    Engine::create(store, BlobArea::new(blobs, Box::new(rng())), Arc::new(ManualClock::new(Time(1 << 40))), Box::new(rng())).unwrap()
}

fn writing(e: &mut Engine) -> Tx<'_> {
    let txn = e.store.transaction(&mut e.store_rng).unwrap();
    Tx { txn, blobs: blobs::Cipher::new(&*e.blobs, &e.blob_stamps), core: &mut e.core, rng: &mut *e.rng, held_pages: Default::default() }
}

/// Whose state is written.
fn state() -> (Tid, Ak) {
    (Tid::from_bytes([5; 24]), Ak::new("t:any.0").unwrap())
}

fn any_writes(seed: u64) {
    let mut pick = osis_base::testenv::picker(seed.wrapping_mul(0x9e37_79b9).wrapping_add(seed));
    let of = [Of::Any, Of::Any, Of::Any, Of::Text, Of::Map(&Of::Text), Of::List(&Of::Text), Of::List(&Of::Any), Of::Map(&Of::Any)][pick(8)];
    let _pages = PageParams::set_test(Some(PageParams { kept: Some([1, 60, 200][pick(3)]), ..PageParams::FORMAT }));
    let src = |n: usize| source(n as u8 + 1);
    let k = state();
    let (tid, ak) = k.clone();
    let mut e = engine();
    let mut tx = writing(&mut e);
    // three who write, each what it heard of and its next counter; what it has not heard of, and what the node has not
    let mut who: Vec<(Fragment, u64, Vec<Fragment>)> = vec![Default::default(); 3];
    let mut waits: Vec<Fragment> = Vec::new();
    let mut held: Vec<(Fragment, Option<Owned>)> = Vec::new();
    let mut owns: Vec<(Fragment, Owned)> = Vec::new();
    let mut whole = Fragment::default();
    for step in 0..40 {
        let at = format!("seed {seed} step {step} of {of:?}");
        let i = pick(3);
        let ts = Ts::from_u64((step as u64 + 1) << 16).unwrap();
        let lo = who[i].1 + 1;
        let w = || Writer::new(ts, src(i), lo);
        let d = if pick(12) == 0 {
            // a false copy: an entry under another key
            let entries: Vec<(Vec<Step>, Eid)> = who[i].0.collections().into_iter().filter_map(|(p, _)| match p.last() {
                Some(Step::Entry(e)) => Some((p[..p.len() - 1].to_vec(), e.clone())),
                _ => None,
            }).collect();
            entries.get(pick(entries.len())).map(|(p, e)| {
                let (mut w, key) = (w(), Writes { pick: &mut pick }.key());
                let v = Writes { pick: &mut pick }.value(Of::Any, 2);
                let f = create(&mut w, &osis_crdt::AnyView, &v).unwrap();
                (Fragment::wrap(&[p.as_slice(), &[Step::Entry(Eid::new(e.dot.clone(), Some(key)))]].concat(), f), w.range())
            })
        } else {
            let mut b = DeltaBuilder::new(&who[i].0, w());
            let mut read = who[i].0.read();
            for _ in 0..1 + pick(2) {
                let op = Writes { pick: &mut pick }.op(read.as_ref(), of);
                let _ = b.apply(&op, &of);
                read = None;
            }
            b.finish()
        };
        if let Some((mut d, r)) = d {
            d.compact();
            who[i].0.join(d.clone());
            who[i].1 = r.hi;
            (0..3).filter(|j| *j != i).for_each(|j| who[j].2.push(d.clone()));
            owns.push((d.clone(), Owned::Range { src: src(i), lo: r.lo, hi: r.hi }));
            waits.push(d);
        }
        if pick(12) == 0 {
            // a snapshot of what one has
            let mut d = who[i].0.clone();
            d.drop_local_chars();
            d.compact();
            if !d.is_empty() {
                waits.push(d);
            }
        }
        for x in who.iter_mut() {
            while !x.2.is_empty() && pick(3) > 0 {
                let d = x.2.remove(if pick(3) == 0 { pick(x.2.len()) } else { 0 });
                x.0.join(d);
            }
        }
        while !waits.is_empty() && pick(4) > 0 {
            let d = waits.remove(if pick(3) == 0 { pick(waits.len()) } else { 0 });
            let own = owns.iter().find(|x| x.0 == d).map(|x| x.1.clone());
            let mut next = whole.clone();
            next.join(d.clone());
            // (a deleted char is kept nowhere)
            next.drop_local_chars();
            if pick(6) == 0 {
                // (a step that fails leaves it as it was)
                tx.settle_placements().unwrap();
                let r = tx.step(crate::engine::Step::Commit, |tx| {
                    join_into_state(tx, &tid, &ak, d.clone(), false)?;
                    Err::<(), _>(Error::Corrupt("a step that fails"))
                });
                assert!(matches!(r, Err(Error::Corrupt("a step that fails"))), "{at}: {r:?}");
            }
            join_into_state(&mut tx, &tid, &ak, d.clone(), false).unwrap_or_else(|e| panic!("{at}: {e:?}"));
            held.push((d, own));
            whole = next;
            // (several writes to one transaction, now and then)
            if pick(3) > 0 {
                check(&mut tx, &k, &whole, &at);
            }
        }
        // one goes that superseded nothing held
        if pick(3) == 0 && !held.is_empty() {
            let n = pick(held.len());
            let (d, Some(own)) = held[n].clone() else { continue };
            let mut rest = Fragment::default();
            held.iter().enumerate().filter(|x| x.0 != n).for_each(|x| _ = rest.join(x.1.0.clone()));
            let mut less = whole.clone();
            less.remove_gone(&|x| own.owns(x));
            if less == rest {
                crate::apply::remove_in_place(&mut tx, &tid, &ak, &d, &[own]).unwrap_or_else(|e| panic!("{at}: {e:?}"));
                    held.remove(n);
                whole = rest;
                check(&mut tx, &k, &whole, &format!("{at}, one gone"));
            }
        }
        match pick(6) {
            0 => tx.evict_pages(&tid, &ak),
            1 => {
                check(&mut tx, &k, &whole, &at);
                tx.core.states.remove(&k);
                tx.core.pages.remove(&k);
            }
            _ => {}
        }
    }
}

/// `f` in a transaction of a new node, with pages of sizes from one record to many.
fn each_size(f: impl Fn(&mut Tx<'_>, &(Tid, Ak), &str)) {
    for kept in (4..400).step_by(4) {
        let _pages = PageParams::set_test(Some(PageParams { kept: Some(kept), ..PageParams::FORMAT }));
        let mut e = engine();
        f(&mut writing(&mut e), &state(), &format!("pages of {kept}"));
    }
}

/// Once a transaction ends here, what is stored is `want`.
fn check(tx: &mut Tx<'_>, k: &(Tid, Ak), want: &Fragment, at: &str) {
    tx.settle_placements().unwrap_or_else(|e| panic!("{at}: {e:?}"));
    let was = (tx.core.states.remove(k), tx.core.pages.remove(k));
    let got = tx.state(&k.0, &k.1).unwrap_or_else(|e| panic!("{at}: {e:?}")).cloned().unwrap_or_default();
    if let Some(idx) = tx.core.pages.get(k).cloned() {
        check_indexes(&mut tx.txn, &k.0, &k.1, &idx, &got).unwrap();
    }
    let plain = |mut f: Fragment| {
        f.drop_local_chars();
        f
    };
    let (got, want) = (plain(got), plain(want.clone()));
    assert!(got == want, "{at} (-: stored, +: joined)\n{}", crate::apply::atomic::text_diff(&format!("{got:#?}"), &format!("{want:#?}")));
    tx.core.states.remove(k);
    tx.core.pages.remove(k);
    was.0.into_iter().for_each(|f| _ = tx.core.states.insert(k.clone(), f));
    was.1.into_iter().for_each(|i| _ = tx.core.pages.insert(k.clone(), i));
}

// spec/crdt.md §8: run it after any change to paging or to a join; it fails in a second where the stories of tests/it/history/paged.rs
// take minutes, but reads no reference and no undo.
#[test]
#[ignore = "a property: notes/gate.md, The selection"]
fn any_writes_are_the_same_in_pages_large() {
    let seeds = osis_base::testenv::Seeds::from_env("OSIS_PAGED_START", "OSIS_PAGED_SEEDS", osis_base::testenv::large(0..2_000));
    seeds.run("any_writes_are_the_same_in_pages_large", |s| format!("OSIS_PAGED_START={s} OSIS_PAGED_SEEDS=1"), any_writes);
}

// spec/crdt.md §5.6: an entry and its false copy under another key, each with pages of its own that are not loaded, stay as they are
// where a write beside them ends.
#[test]
fn a_write_ends_beside_a_false_copy() {
    let map = |x: &[&str]| Value::Map(x.iter().map(|k| (Value::Str((*k).into()), Value::Int(0))).collect());
    let writes = |n: u8, v: &Value| create(&mut Writer::new(Ts::from_u64(u64::from(n) << 16).unwrap(), source(n), 1), &Of::Any, v).unwrap();
    let real = writes(1, &Value::Map([(Value::Str("j".into()), map(&["a", "b", "c"]))].into()));
    let Some((Step::Entry(j), _)) = real.collections().into_iter().find_map(|(p, f)| Some((p.first()?.clone(), f))) else { unreachable!() };
    let lie = Fragment::wrap(&[Step::Entry(Eid::new(j.dot, Some(Value::Str("k".into()))))], writes(2, &map(&["d", "e", "f"])));
    let ends = writes(3, &map(&["y"]));
    each_size(|tx, k, at| {
        let mut whole = Fragment::default();
        for x in [&real, &lie] {
            whole.join(x.clone());
            join_into_state(tx, &k.0, &k.1, x.clone(), false).unwrap();
        }
        join_into_state(tx, &k.0, &k.1, ends.clone(), false).unwrap();
        tx.core.states.remove(k);
        tx.core.pages.remove(k);
        crate::apply::remove_in_place(tx, &k.0, &k.1, &ends, &[Owned::Range { src: source(3), lo: 1, hi: 9 }]).unwrap();
        check(tx, k, &whole, at);
    });
}

// notes/engine-paged-design.md: writes are taken out where the body that held them holds them, though all of the state is loaded, and
// of what was written before no page is written again.
#[test]
fn taking_writes_out_looks_at_no_other() {
    let counts = [500, 5_000].map(|n| {
        let k = state();
        let mut e = engine();
        let mut tx = writing(&mut e);
        let w = |n: u8| Writer::new(Ts::from_u64((u64::from(n) + 1) << 16).unwrap(), source(n), 1);
        let ints = |n: i64| Value::Set((0..n).map(Value::Int).collect());
        join_into_state(&mut tx, &k.0, &k.1, create(&mut w(1), &Of::Any, &ints(n)).unwrap(), false).unwrap();
        // (in the first page, and in the last)
        let more = [0, 2].map(|by| create(&mut w(by), &Of::Any, &ints(3)).unwrap());
        for x in &more {
            join_into_state(&mut tx, &k.0, &k.1, x.clone(), false).unwrap();
        }
        tx.load(&k.0, &k.1).unwrap();
        osis_base::costs::take();
        crate::apply::remove_in_place(&mut tx, &k.0, &k.1, &more[1], &[Owned::Range { src: source(2), lo: 1, hi: 9 }]).unwrap();
        let did = osis_base::costs::take();
        did.iter().find(|x| x.0 == "state page write").map(|x| x.2)
    });
    assert_eq!(counts, [Some(1); 2]);
}

// notes/engine-paged-design.md: a record a join puts across the bounds of two pages is found from either.
#[test]
fn a_record_across_two_pages() {
    let mut all = Fragment::default();
    let mut write = |n: u8, ts: u64, lo: u64, op: Op| {
        let mut b = DeltaBuilder::new(&all, Writer::new(Ts::from_u64(ts << 16).unwrap(), source(n), lo));
        b.apply(&PathOp { path: Vec::new(), op }, &Of::Text).unwrap();
        let mut d = b.finish().unwrap().0;
        d.compact();
        all.join(d.clone());
        d
    };
    let text = |s: &str| vec![Value::Str(s.into())];
    let first = write(1, 1, 1, Op::Set(Value::Str("aaaaaaaaaa".into())));
    let last = write(3, 2, 1, Op::Insert { at: 10, items: text("zzzz") });
    let b = write(2, 3, 1, Op::Insert { at: 10, items: text("bb") });
    let c = write(2, 4, 3, Op::Insert { at: 12, items: text("c") });
    let d = write(2, 5, 4, Op::Insert { at: 13, items: text("dd") });
    let cut = write(3, 6, 5, Op::Delete { at: 10, len: 5 });
    each_size(|tx, k, at| {
        // a page begins with "c", which ends; then all of "bbcdd" is deleted as one record, and the rest of it comes
        let mut whole = Fragment::default();
        for x in [&first, &last, &c] {
            join_into_state(tx, &k.0, &k.1, x.clone(), false).unwrap();
            whole.join(x.clone());
        }
        let own = Owned::Range { src: source(2), lo: 3, hi: 4 };
        crate::apply::remove_in_place(tx, &k.0, &k.1, &c, std::slice::from_ref(&own)).unwrap();
        whole.remove_gone(&|d| own.owns(d));
        for x in [&cut, &d, &b] {
            join_into_state(tx, &k.0, &k.1, x.clone(), false).unwrap();
            whole.join(x.clone());
            check(tx, k, &whole, at);
            tx.core.states.remove(k);
            tx.core.pages.remove(k);
        }
    });
}
