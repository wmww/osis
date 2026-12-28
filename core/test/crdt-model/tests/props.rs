//! Property tests of spec/crdt.md §1-§9 (list: notes/crdt.md, Reference model) against the reference model.
use crdt_model::death;
use crdt_model::gen::{kitchen_sink, random_op, random_value, Rng};
use crdt_model::ops::{self, Ty, Writer};
use crdt_model::received::Received;
use crdt_model::stamp::{Dot, Source};
use crdt_model::state::Frag;
use crdt_model::value::Value;
use crdt_model::wire::{decode_delta, decode_snapshot, encode_delta, encode_snapshot, sources_of, Ctx};
use proptest::prelude::*;

/// Encode a delta, check that it and another encoding of it (`Ctx::loosely`) read back, return the decoded fragment.
fn roundtrip(f: &Frag, w: &Writer) -> Frag {
    let mut cx = Ctx::new(w.ts, w.source.clone(), w.lo);
    let bytes = encode_delta(f, [7; 16], &mut cx);
    // decoded as a writer's delta: range and writer-only rules checked (§2.3, §3.3)
    let mut cx2 = Ctx::writer(w.ts, w.source.clone(), w.lo, w.hi());
    let g = decode_delta(&bytes, &mut cx2).expect("decodes");
    let loose = encode_delta(f, [7; 16], &mut Ctx::new(w.ts, w.source.clone(), w.lo).loosely());
    assert_ne!(loose, bytes);
    let l = decode_delta(&loose, &mut Ctx::writer(w.ts, w.source.clone(), w.lo, w.hi())).expect("the loose form decodes");
    assert_eq!(l, g, "the loose form reads alike");
    assert_eq!(&g, f, "decoded fragment equals the original");
    g
}

/// Snapshot bytes of a state as a compactor would write them.
fn snapshot(f: &Frag) -> Vec<u8> {
    encode_delta(f, [0; 16], &mut Ctx::new(1 << 40, Source::session(250, 0), 1))
}

/// One commit's counter range: `(source, lo, hi)`.
type Range = (Source, u64, u64);

fn range(w: &Writer) -> Range {
    (w.source.clone(), w.lo, w.hi())
}

/// Predicate over origin dots: the dot lies in one of `ranges`.
fn in_ranges(ranges: &[Range]) -> impl Fn(&Dot) -> bool + '_ {
    move |d: &Dot| ranges.iter().any(|(s, lo, hi)| d.source == *s && (*lo..*hi).contains(&d.ctr))
}

struct Replica {
    w: Writer,
    /// Every body received (deltas and snapshots, duplicates included).
    bodies: Vec<Frag>,
    /// The join of `bodies`, each without the expired writes.
    state: Option<Frag>,
    /// Commits whose T this replica's clock has reached (§4.7).
    expired: Vec<Range>,
    received: Received,
}

impl Replica {
    /// `held` of the bodies with `d` added: its join with `d` without the gone writes.
    fn apply(&mut self, d: Frag) {
        self.bodies.push(d.clone());
        let mut d = d;
        d.remove_gone(&in_ranges(&self.expired));
        apply(&mut self.state, d);
    }
    fn expire(&mut self, r: &Range) {
        if !self.expired.contains(r) {
            self.expired.push(r.clone());
        }
        self.state = held(&self.bodies, &in_ranges(&self.expired));
    }
}

/// A node's state (§4.6, §4.7): the join of the bodies it holds, each without the writes `gone` names.
fn held(bodies: &[Frag], gone: &dyn Fn(&Dot) -> bool) -> Option<Frag> {
    let mut st = None;
    for b in bodies {
        let mut b = b.clone();
        b.remove_gone(gone);
        apply(&mut st, b);
    }
    st
}

struct Commit {
    w: Writer,
    delta: Frag,
    expiring: bool,
}

/// A compactor's snapshot (§8): no write of an expiring commit, expired or not, frontiers from receipts.
/// Round-trips it and returns what a receiver decodes.
fn snapshot_transfer(st: &Frag, received: &Received, expiring: &[Range]) -> (Frag, Vec<(Source, u64)>) {
    let mut f = st.clone();
    f.remove_gone(&in_ranges(expiring));
    // frontiers of the sources left in the fragment only (§8)
    let traced = sources_of(&f, &mut Ctx::new(1 << 40, Source::session(250, 0), 1));
    let fr: Vec<(Source, u64)> = received.frontiers().into_iter().filter(|(s, _)| traced.contains(s)).collect();
    let mut cx = Ctx::new(1 << 40, Source::session(250, 0), 1);
    let bytes = encode_snapshot(&f, &fr, [3; 16], &mut cx);
    let mut cx2 = Ctx::new(1 << 40, Source::session(250, 0), 1);
    let (g, fr2) = decode_snapshot(&bytes, &mut cx2).expect("snapshot decodes");
    let loose = encode_snapshot(&f, &fr, [3; 16], &mut Ctx::new(1 << 40, Source::session(250, 0), 1).loosely());
    let (l, mut lfr) = decode_snapshot(&loose, &mut Ctx::new(1 << 40, Source::session(250, 0), 1)).expect("the loose form decodes");
    assert_eq!(l, g, "the loose form reads alike");
    lfr.sort();
    assert_eq!(lfr, fr, "the loose form's frontiers");
    let mut sorted = fr2.clone();
    sorted.sort();
    assert_eq!(sorted, fr, "frontiers round-trip");
    assert_eq!(snapshot(&g), snapshot(&f), "snapshot fragment round-trips");
    (g, fr2)
}

/// Run `rounds` of random ops on `n` replicas, deliver every delta to everyone in random order with
/// duplicates, and check convergence of reads and snapshots. With `expiry`, some commits expire: each replica
/// reaches their T at random points, mid-way snapshots carry none of their writes, and at the end all have expired.
/// Returns the final state.
fn converge(seed: u64, ty: &Ty, n: usize, rounds: usize, partial: bool, expiry: bool) -> Option<Frag> {
    let mut r = Rng(seed | 1);
    let mut reps: Vec<Replica> =
        (0..n).map(|i| Replica { w: Writer { keyed: i % 2 == 1, ..Writer::new(Source::session(i as u8 + 1, 0), 1 << 16, 0) }, bodies: vec![], state: None, expired: vec![], received: Received::default() }).collect();
    let mut commits: Vec<Commit> = Vec::new();
    for round in 0..rounds {
        for i in 0..n {
            // clocks drift: each writer's ts jumps by a random amount, so concurrency is realistic
            let ts = ((round as u64 * 10 + r.below(10) as u64 + 1) << 16) + i as u64;
            let rep = &mut reps[i];
            let t = ts.max(rep.w.ts + 1);
            let before = rep.w.clone();
            rep.w.next_commit(t);
            let Some(d) = random_op(&mut r, &mut rep.w, ty, rep.state.as_ref()) else {
                rep.w = before; // no commit, no counters consumed
                continue;
            };
            let d = roundtrip(&d, &rep.w);
            let expiring = expiry && r.chance(1, 4);
            rep.apply(d.clone());
            let (src, lo, hi) = range(&rep.w);
            rep.received.add(&src, lo, hi);
            commits.push(Commit { w: rep.w.clone(), delta: d, expiring });
        }
        if partial && r.chance(1, 2) {
            // deliver a random subset to a random replica mid-way (state must stay well-formed)
            let i = r.below(n);
            for c in commits.iter() {
                if r.chance(1, 3) {
                    reps[i].apply(c.delta.clone());
                    let (src, lo, hi) = range(&c.w);
                    reps[i].received.add(&src, lo, hi);
                }
            }
        }
        let expiring: Vec<Range> = commits.iter().filter(|c| c.expiring).map(|c| range(&c.w)).collect();
        if expiry && r.chance(1, 2) {
            // a replica's clock passes the T of some expiring commits, received or not
            let i = r.below(n);
            for x in &expiring {
                if r.chance(1, 2) {
                    reps[i].expire(x);
                }
            }
        }
        if expiry && r.chance(1, 3) {
            let (i, j) = (r.below(n), r.below(n));
            if let Some(st) = reps[i].state.clone() {
                let (g, fr) = snapshot_transfer(&st, &reps[i].received, &expiring);
                reps[j].apply(g);
                reps[j].received.add_frontiers(&fr);
            }
        }
    }
    let expiring: Vec<Range> = commits.iter().filter(|c| c.expiring).map(|c| range(&c.w)).collect();
    // full delivery in random order with duplicates; every replica's clock passes every T somewhere in between
    for i in 0..n {
        let mut order: Vec<usize> = (0..commits.len()).collect();
        for k in (1..order.len()).rev() {
            let j = r.below(k + 1);
            order.swap(k, j);
        }
        let expire_at = r.below(order.len() + 1);
        for (pos, k) in order.into_iter().enumerate() {
            if pos == expire_at {
                expiring.iter().for_each(|x| reps[i].expire(x));
            }
            reps[i].apply(commits[k].delta.clone());
            if r.chance(1, 4) {
                reps[i].apply(commits[k].delta.clone());
            }
            let (src, lo, hi) = range(&commits[k].w);
            reps[i].received.add(&src, lo, hi);
        }
        expiring.iter().for_each(|x| reps[i].expire(x));
    }
    let reads: Vec<Option<Value>> = reps.iter().map(|x| x.state.as_ref().and_then(|s| s.read())).collect();
    let snaps: Vec<Vec<u8>> = reps.iter().map(|x| x.state.as_ref().map_or(vec![], snapshot)).collect();
    for i in 1..n {
        assert_eq!(reads[0], reads[i], "reads converge (replica {i})");
        assert_eq!(snaps[0], snaps[i], "snapshots converge (replica {i})");
    }
    // reference: every delta once, the expired ones never held
    let reference = held(&commits.iter().filter(|c| !c.expiring).map(|c| c.delta.clone()).collect::<Vec<_>>(), &|_| false);
    assert_eq!(reference.as_ref().map_or(vec![], snapshot), snaps[0], "matches join-then-expire");
    // frontiers cover every commit, and a fresh node bootstrapped from a snapshot reads the same
    for rep in &reps {
        for x in &reps {
            assert_eq!(rep.received.frontier(&x.w.source), commits.iter().filter(|c| c.w.source == x.w.source).map(|c| c.w.hi() - 1).max().unwrap_or(0));
        }
    }
    if let Some(st) = &reps[0].state {
        let (g, _) = snapshot_transfer(st, &reps[0].received, &expiring);
        let mut fresh = Replica { w: Writer::new(Source::session(200, 0), 1, 1), bodies: vec![], state: None, expired: expiring.clone(), received: Received::default() };
        fresh.apply(g);
        assert_eq!(fresh.state.as_ref().and_then(|s| s.read()), reads[0], "snapshot bootstrap reads the same");
    }
    reps.swap_remove(0).state
}

fn apply(state: &mut Option<Frag>, d: Frag) {
    match state {
        None => {
            let mut s = d;
            s.prune(None);
            *state = Some(s);
        }
        Some(s) => s.join(d),
    }
}

fn join3(a: &Frag, b: &Frag) -> Frag {
    let mut x = a.clone();
    x.join(b.clone());
    x
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64), .. ProptestConfig::default() })]

    /// The dot rule's statement (`crdt_model::writes`) is sound: a fragment is the join of its writes.
    #[test]
    fn fragment_is_join_of_its_writes(seed in any::<u64>()) {
        for ty in [if seed % 2 == 0 { kitchen_sink() } else { Ty::Text }] {
            if let Some(f) = converge(seed, &ty, 3, 6, true, true) {
                let mut j = crdt_model::writes::join_all(crdt_model::writes::writes(&f).into_iter().map(|w| w.1)).unwrap_or_else(|| Frag::empty(f.enc()));
                j.prune(None);
                prop_assert_eq!(j, f);
            }
        }
    }

    /// spec/history.md §1 (live write; covered): a state holds each of its writes and covers each alone.
    #[test]
    fn state_holds_and_covers_its_writes(seed in any::<u64>()) {
        for ty in [if seed % 2 == 0 { kitchen_sink() } else { Ty::Text }] {
            if let Some(f) = converge(seed, &ty, 3, 6, true, true) {
                let held = death::keys(&f);
                for (n, w) in crdt_model::writes::writes(&f) {
                    prop_assert!(death::holds(&held, &n), "{:?}", n);
                    prop_assert!(death::covers(&f, &w), "{:?}", n);
                }
            }
        }
    }

    /// §4.8: death is monotone in the join: a write another supersedes alone is dead in a join holding both.
    #[test]
    fn superseded_write_is_dead_in_the_join(seed in any::<u64>()) {
        for ty in [if seed % 2 == 0 { kitchen_sink() } else { Ty::Text }] {
            // two parts of one history: its writes split by a seeded coin
            let Some(f) = converge(seed, &ty, 3, 4, true, true) else { continue };
            let mut r = Rng(seed | 1);
            let (mut a, mut b) = (Frag::empty(f.enc()), Frag::empty(f.enc()));
            for (_, w) in crdt_model::writes::writes(&f) {
                if r.chance(1, 2) { a.join(w) } else { b.join(w) }
            }
            let mut ab = a.clone();
            ab.join(b.clone());
            let wins = death::winning(&ab);
            let bw = crdt_model::writes::writes(&b);
            for (n, w) in crdt_model::writes::writes(&a) {
                if let Some((m, _)) = bw.iter().find(|(_, s)| death::supersedes(s, &w)) {
                    prop_assert!(!wins.contains(&death::key(&n)), "{:?} superseded by {:?}", n, m);
                }
            }
        }
    }

    /// Convergence (`converge`): the seed picks the type, whether replicas miss commits and whether commits expire.
    #[test]
    fn convergence(seed in any::<u64>()) {
        let list = Ty::List(Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Text)].into_iter().collect())));
        let (ty, rounds, partial, expiry) = match seed % 6 {
            0 => (kitchen_sink(), 6, true, false),
            1 => (kitchen_sink(), 6, true, true),
            2 => (Ty::Text, 10, true, true),
            3 => (Ty::Text, 12, true, false),
            4 => (list, 8, false, true),
            _ => (list, 8, true, false),
        };
        converge(seed, &ty, 3, rounds, partial, expiry);
    }

    #[test]
    fn lattice_laws(seed in any::<u64>()) {
        // three states built from random ops by different writers
        let ty = kitchen_sink();
        let mut r = Rng(seed | 1);
        let mut states = Vec::new();
        let mut ranges: Vec<Range> = Vec::new();
        for i in 0..3u8 {
            let mut w = Writer::new(Source::session(i + 1, 0), ((r.below(5) as u64 + 1) << 16) + i as u64, 1);
            let mut st: Option<Frag> = None;
            for k in 0..4 {
                w.next_commit(w.ts + ((r.below(3) as u64) << 16) + 1 + k);
                if let Some(d) = random_op(&mut r, &mut w, &ty, st.as_ref()) {
                    apply(&mut st, d);
                    ranges.push(range(&w));
                }
            }
            states.push(st.unwrap_or_else(|| { let mut f = Frag::empty(4); f.prune(None); f }));
        }
        let (a, b, c) = (&states[0], &states[1], &states[2]);
        prop_assert_eq!(join3(a, b), join3(b, a), "commutative");
        prop_assert_eq!(join3(&join3(a, b), c), join3(a, &join3(b, c)), "associative");
        prop_assert_eq!(join3(a, a), a.clone(), "idempotent");
        prop_assert_eq!(join3(&join3(a, b), b), join3(a, b), "absorbing");

        // expiry and purge (§4.7): removing a random set of commits' writes is idempotent, and the join stays lawful
        let expired: Vec<Range> = ranges.into_iter().filter(|_| r.chance(1, 2)).collect();
        let strip = |f: &Frag| { let mut g = f.clone(); g.remove_gone(&in_ranges(&expired)); g };
        prop_assert_eq!(strip(&strip(a)), strip(a), "removal idempotent");
        let (sa, sb, sc) = (strip(a), strip(b), strip(c));
        prop_assert_eq!(join3(&join3(&sa, &sb), &sc), join3(&sa, &join3(&sb, &sc)), "associative after removal");
    }

    #[test]
    fn diff_reaches_value(seed in any::<u64>()) {
        let ty = kitchen_sink();
        let mut r = Rng(seed | 1);
        let mut w = Writer::new(Source::session(1, 0), 1 << 16, 1);
        let mut st: Option<Frag> = None;
        for k in 0..6u64 {
            w.next_commit(((k + 2) << 16) + 1);
            let v = random_value(&mut r, &ty, 0);
            if let Some(d) = crdt_model::diff::diff(&mut w, st.as_ref(), &ty, &v) {
                let d = roundtrip(&d, &w);
                apply(&mut st, d);
            }
            prop_assert_eq!(st.as_ref().unwrap().read(), Some(v));
        }
    }

    #[test]
    fn embeddings_commute_with_join(seed in any::<u64>()) {
        // two register writes (int) joined then embedded == embedded then joined, for counter/max/min;
        // a string register joined into a text state equals joining its embedding.
        let mut r = Rng(seed | 1);
        let mk = |r: &mut Rng, i: u8, s: &str| {
            let w = Writer::new(Source::session(i, 0), ((r.below(4) as u64 + 1) << 16) + i as u64, 1);
            let v = if s.is_empty() { Value::Int(r.below(9) as i64 - 4) } else { Value::Str(s.to_string()) };
            Frag::Register { reset: None, write: Some((w.delta(), v)) }
        };
        for enc in [1u8, 2, 3] {
            let (a, b) = (mk(&mut r, 1, ""), mk(&mut r, 2, ""));
            let mut ab = a.clone();
            ab.join(b.clone());
            let e_ab = crdt_model::embed::embed(&ab, enc).unwrap();
            let mut ea = crdt_model::embed::embed(&a, enc).unwrap();
            ea.join(crdt_model::embed::embed(&b, enc).unwrap());
            prop_assert_eq!(ea.read(), e_ab.read(), "enc {}", enc);
        }
        let (a, b) = (mk(&mut r, 1, "hello"), mk(&mut r, 2, "world"));
        let mut text = crdt_model::embed::embed(&a, 9).unwrap();
        text.prune(None);
        let mut via_reg = text.clone();
        via_reg.join(b.clone());
        let mut via_emb = text.clone();
        via_emb.join(crdt_model::embed::embed(&b, 9).unwrap());
        prop_assert_eq!(via_reg.read(), via_emb.read());
        let mut ab = a.clone();
        ab.join(b.clone());
        prop_assert_eq!(via_reg.read(), ab.read(), "text read equals the LWW winner");
    }

    #[test]
    fn unmerge_removes_author(seed in any::<u64>()) {
        let ty = kitchen_sink();
        let st = converge(seed, &ty, 3, 4, false, false);
        let Some(mut st) = st else { return Ok(()) };
        st.unmerge(&|d| d.source == Source::session(2, 0));
        let mut stamps = Vec::new();
        st.stamps(&mut stamps);
        for s in stamps {
            prop_assert!(*s.dot.source.author() != Source::session(2, 0), "node 2 stamp survived: {:?}", s);
        }
        let _ = st.read();
        let _ = snapshot(&st);
    }
}

/// §4.6: an invalid delta loses only its own writes. A valid write nested in an entry the invalid delta created stays,
/// so the held bodies un-merged join to what a node that never held the invalid delta holds.
#[test]
fn unmerge_keeps_others_nested_writes() {
    use crdt_model::stamp::Stamp;
    use crdt_model::state::{Composite, Entry};
    let (good, bad) = (Source::session(1, 0), Source::session(2, 0));
    let st = |ts, src: &Source, ctr| Stamp::new(ts, src.clone(), ctr);
    let reg = |s: Stamp, v: &str| Frag::Register { reset: None, write: Some((s, Value::Str(v.into()))) };
    let entry = |created: Option<Stamp>, frag: Frag| Entry { reset: None, frag: Some(Box::new(frag)), created };
    let map = |es: Vec<((Dot, &str), Entry)>| Frag::Map { c: Composite::default(), entries: es.into_iter().map(|((d, k), e)| ((d, Some(Value::Str(k.into()))), e)).collect() };
    let dot = |src: &Source, ctr| Dot { source: src.clone(), ctr };
    let is_bad = |d: &Dot| d.source == bad;
    let (db, e) = (dot(&bad, 1), dot(&bad, 2));
    // the invalid delta: entry `k` holding entry `x`
    let theirs = map(vec![((db.clone(), "k"), entry(Some(st(10, &bad, 1)), map(vec![((e.clone(), "x"), entry(Some(st(10, &bad, 2)), reg(st(10, &bad, 3), "1")))])))]);
    // a valid write into `x`
    let write = map(vec![((db.clone(), "k"), entry(None, map(vec![((e.clone(), "x"), entry(None, reg(st(20, &good, 1), "2")))])))]);
    let mut gone = theirs.clone();
    gone.unmerge(&is_bad);
    assert!(gone.read().is_none(), "the invalid delta's own writes go: {gone:?}");
    let mut kept = write.clone();
    kept.unmerge(&is_bad);
    assert_eq!(kept, write, "the valid nested write stays");
    let (mut held, mut never) = (None, None);
    apply(&mut held, gone);
    apply(&mut held, kept);
    apply(&mut never, write);
    assert_eq!(held, never, "holding the invalid delta changes nothing");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64), .. ProptestConfig::default() })]

    #[test]
    fn join_laws_across_encodings(seed in any::<u64>()) {
        // §7: fragments of unrelated encodings meeting at one position still join
        // commutatively and associatively.
        let mut r = Rng(seed | 1);
        let Ty::Struct(fts) = kitchen_sink() else { unreachable!() };
        let tys: Vec<&Ty> = fts.values().collect();
        let mut frags = Vec::new();
        for i in 0..3u8 {
            let ty = tys[r.below(tys.len())];
            let mut w = Writer::new(Source::session(i + 1, 0), ((r.below(4) as u64 + 1) << 16) + i as u64, 1);
            let mut st: Option<Frag> = None;
            for k in 0..3 {
                w.next_commit(w.ts + ((r.below(3) as u64) << 16) + 1 + k);
                if let Some(d) = random_op(&mut r, &mut w, ty, st.as_ref()) {
                    apply(&mut st, d);
                }
            }
            frags.push(st.unwrap_or_else(|| { let mut f = Frag::empty(ty.enc()); f.prune(None); f }));
        }
        let (a, b, c) = (&frags[0], &frags[1], &frags[2]);
        prop_assert_eq!(join3(a, b), join3(b, a), "commutative");
        prop_assert_eq!(join3(&join3(a, b), c), join3(a, &join3(b, c)), "associative");
        prop_assert_eq!(join3(a, a), a.clone(), "idempotent");
    }
}

/// Bootstrap convergence (§8, spec/history.md §5 "covered"): a fresh node joins from a snapshot mid-way, everyone
/// keeps editing, and the fresh node ends up reading what a full-history node does and holding a state below it
/// (the snapshot dropped deleted chars, spec/crdt.md §3.3: an undelete's copy fills the read, not the creation's copy).
fn converge_bootstrap(seed: u64, ty: &Ty, rounds: usize) {
    let mut r = Rng(seed | 1);
    let n = 3;
    let mut reps: Vec<Replica> =
        (0..n).map(|i| Replica { w: Writer { keyed: i % 2 == 1, ..Writer::new(Source::session(i as u8 + 1, 0), 1 << 16, 0) }, bodies: vec![], state: None, expired: vec![], received: Received::default() }).collect();
    let mut commits: Vec<Commit> = Vec::new();
    let mut joined_at = 0usize;
    for round in 0..rounds {
        if round == rounds / 2 {
            // deliver everything so far to replica 0, snapshot it, bootstrap a fresh replica from it
            for c in &commits {
                reps[0].apply(c.delta.clone());
                let (src, lo, hi) = range(&c.w);
                reps[0].received.add(&src, lo, hi);
            }
            let mut fresh = Replica { w: Writer::new(Source::session(9, 0), 1 << 16, 0), bodies: vec![], state: None, expired: vec![], received: Received::default() };
            if let Some(st) = &reps[0].state {
                let (g, fr) = snapshot_transfer(st, &reps[0].received, &[]);
                fresh.apply(g);
                fresh.received.add_frontiers(&fr);
            }
            reps.push(fresh);
            joined_at = commits.len();
        }
        for i in 0..reps.len() {
            let ts = ((round as u64 * 10 + r.below(10) as u64 + 1) << 16) + i as u64;
            let rep = &mut reps[i];
            let t = ts.max(rep.w.ts + 1);
            let before = rep.w.clone();
            rep.w.next_commit(t);
            let Some(d) = random_op(&mut r, &mut rep.w, ty, rep.state.as_ref()) else {
                rep.w = before;
                continue;
            };
            let d = roundtrip(&d, &rep.w);
            rep.apply(d.clone());
            commits.push(Commit { w: rep.w.clone(), delta: d, expiring: false });
        }
        // random partial delivery of post-join commits to everyone, pre-join ones to the old replicas
        for i in 0..reps.len() {
            for (k, c) in commits.iter().enumerate() {
                if (k >= joined_at || i < n) && r.chance(1, 3) {
                    reps[i].apply(c.delta.clone());
                }
            }
        }
    }
    for i in 0..reps.len() {
        for (k, c) in commits.iter().enumerate() {
            if k >= joined_at || i < n {
                reps[i].apply(c.delta.clone());
            }
        }
    }
    let reads: Vec<Option<Value>> = reps.iter().map(|x| x.state.as_ref().and_then(|s| s.read())).collect();
    let snaps: Vec<Vec<u8>> = reps.iter().map(|x| x.state.as_ref().map_or(vec![], snapshot)).collect();
    for i in 1..reps.len() {
        assert_eq!(reads[0], reads[i], "reads converge (replica {i})");
        if i < n {
            assert_eq!(snaps[0], snaps[i], "snapshots converge (replica {i})");
        } else if let (Some(full), Some(fresh)) = (&reps[0].state, &reps[i].state) {
            let mut j = full.clone();
            j.join(fresh.clone());
            assert_eq!(snapshot(&j), snaps[0], "the bootstrapped replica holds nothing beyond the full one");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64), .. ProptestConfig::default() })]

    /// Bootstrap convergence (`converge_bootstrap`): the seed picks the type.
    #[test]
    fn bootstrap_convergence(seed in any::<u64>()) {
        let list = Ty::List(Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Text), (3, Ty::Set(Box::new(Ty::Register)))].into_iter().collect())));
        match seed % 3 {
            0 => converge_bootstrap(seed, &list, 8),
            1 => converge_bootstrap(seed, &kitchen_sink(), 6),
            _ => converge_bootstrap(seed, &Ty::Text, 10),
        }
    }
}

/// A commit of the history before a grant without history: its delta, range, and expiry (`None`: lasting).
struct Timed {
    delta: Frag,
    range: Range,
    expires: Option<u64>,
}

/// The expiry of the commit holding origin dot `d` (`None`: lasting).
fn expiry_of(h: &[Timed], d: &Dot) -> Option<u64> {
    h.iter().find(|c| in_ranges(std::slice::from_ref(&c.range))(d)).and_then(|c| c.expires)
}

/// The writer's state at clock `t` (§4.7): the join of every body, each without the writes ended by `t`.
fn state_at(h: &[Timed], t: u64) -> Option<Frag> {
    held(&h.iter().map(|c| c.delta.clone()).collect::<Vec<_>>(), &|d| expiry_of(h, d).is_some_and(|x| x <= t))
}

/// The snapshots a writer holding `h` writes at clock 0 for a grant without history (spec/crdt.md §8 Values,
/// spec/keys.md §11), each as the writer's state reads just before it ends: the lasting one
/// with every expiring write gone, each expiring one with the writes ending before it gone, restricted to its
/// expiry's writes.
fn cut(h: &[Timed]) -> (Option<Frag>, Vec<(u64, Frag)>) {
    let bodies: Vec<Frag> = h.iter().map(|c| c.delta.clone()).collect();
    let ts: std::collections::BTreeSet<u64> = h.iter().filter_map(|c| c.expires).collect();
    let only = |f: Option<Frag>, t: u64| {
        f.map(|mut f| {
            f.keep_writes(&|d| expiry_of(h, d) == Some(t));
            f.prune(None);
            f
        })
    };
    let lasting = held(&bodies, &|d| expiry_of(h, d).is_some());
    let expiring = ts.iter().filter_map(|&t| only(held(&bodies, &|d| expiry_of(h, d).is_some_and(|x| x < t)), t).map(|f| (t, f))).collect();
    (lasting, expiring)
}

/// Snapshots cut (`cut`) against the history they are cut from: at every clock `t`, a holder of those snapshots alone
/// (each expiring one dropped at its T) reads what the writer holding the history reads (from now: the current
/// state, and every write that reads again when what superseded it ends); and a node holding the lasting snapshot
/// and any of the expiring deltas reads as one holding those and the lasting deltas (§4.7 Snapshots: as without the
/// others). `Err` names the first difference.
fn cut_reads_as_history(h: &[Timed], r: &mut Rng) -> Result<(), String> {
    let (lasting, expiring) = cut(h);
    let last_t = h.iter().filter_map(|c| c.expires).max().unwrap_or(0);
    let read = |f: Option<Frag>| f.and_then(|f| f.read());
    for t in 0..=last_t {
        let held_cut: Vec<Frag> = lasting.iter().cloned().chain(expiring.iter().filter(|e| e.0 > t).map(|e| e.1.clone())).collect();
        let (got, want) = (read(held(&held_cut, &|_| false)), read(state_at(h, t)));
        if got != want {
            return Err(format!("at t {t}: the holder granted without history reads {got:?}, the history {want:?}"));
        }
    }
    for _ in 0..4 {
        let some: Vec<&Timed> = h.iter().filter(|c| c.expires.is_some() && r.chance(1, 2)).collect();
        let with_lasting: Vec<Frag> = lasting.iter().cloned().chain(some.iter().map(|c| c.delta.clone())).collect();
        let with_history: Vec<Frag> = h.iter().filter(|c| c.expires.is_none()).chain(some.iter().copied()).map(|c| c.delta.clone()).collect();
        let (got, want) = (read(held(&with_lasting, &|_| false)), read(held(&with_history, &|_| false)));
        if got != want {
            return Err(format!("the lasting snapshot with {} expiring deltas reads {got:?}, as without the others {want:?}", some.len()));
        }
    }
    Ok(())
}

/// A random history of `ty` before a grant without history: three writers, each commit lasting or expiring at 1 to 3.
fn timed_history(seed: u64, ty: &Ty) -> Vec<Timed> {
    let mut r = Rng(seed | 1);
    let sources = (1..=3).map(|i| Source::session(i, 0)).collect();
    let rounds = 3 + r.below(4);
    crdt_model::gen::history(&mut r, std::slice::from_ref(ty), sources, rounds, false, true, false)
        .into_iter()
        .map(|c| Timed { range: range(&c.w), delta: c.delta, expires: r.chance(1, 2).then(|| 1 + r.below(3) as u64) })
        .collect()
}

fn cut_types() -> [Ty; 4] {
    [
        kitchen_sink(),
        Ty::Text,
        Ty::Map(Box::new(Ty::Register), Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Text)].into_iter().collect()))),
        Ty::List(Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Set(Box::new(Ty::Register)))].into_iter().collect()))),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64), .. ProptestConfig::default() })]

    /// spec/crdt.md §8 Values, spec/keys.md §11: snapshots cut as each
    /// reads just before it ends give the holder granted without history what the history gives, at every clock.
    #[test]
    fn cuts_read_as_history(seed in any::<u64>()) {
        let tys = cut_types();
        let h = timed_history(seed, &tys[(seed % 4) as usize]);
        let r = cut_reads_as_history(&h, &mut Rng(seed ^ 7));
        prop_assert!(r.is_ok(), "{}", r.unwrap_err());
    }
}

/// spec/sync-compaction.md §2 Superseded parts, at nodes that write on what they hold. Node 0, the author, edits
/// few places often; nodes 1 and 2 write too; node 3 only reads. Each node holds what reached it and drops a held
/// part of the author's that a held valid later part supersedes (`supersede::supersedes`), forgetting it whole:
/// an exchange offers a node only what the peer holds that was not offered it before (a stream's listing), so a
/// forgotten part is not taken again. A held part turning invalid at a node (a fall) makes it ask its peers for
/// every part they hold again. Writers build ops on what they hold; once node 2 or 3 removes the author, the
/// author's commits it never received turn invalid. With every body spread, each node reads as the join of every
/// valid commit.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Supersede {
    /// The rule.
    Full,
    /// A part creating records superseded too, while no other held part writes into them: a removal of the
    /// superseder's entry, written where the part was dropped, leaves the part's entry live in the full join.
    Records,
    /// A fall asks nothing again: a part dropped stays gone where a holder still has it.
    NoAsk,
}

#[derive(Default, Clone)]
struct SNode {
    held: std::collections::BTreeSet<usize>,
    /// What peers offered it since it last asked again (a stream's listing; it holds what it took).
    offered: std::collections::BTreeSet<usize>,
    /// Every commit that ever reached it (the removal's frontier).
    received: std::collections::BTreeSet<usize>,
}

/// Counts over a run of `supersede_world`.
#[derive(Default, Debug)]
struct SCounts {
    fired: usize,
    asked: usize,
}

struct SWorld<'a> {
    commits: Vec<crdt_model::gen::Commit>,
    created: Vec<std::collections::BTreeSet<Dot>>,
    invalid: std::collections::BTreeSet<usize>,
    rule: Supersede,
    n: &'a mut SCounts,
    sup: std::collections::HashMap<(usize, usize), bool>,
}

impl SWorld<'_> {
    fn author(&self, k: usize) -> bool {
        self.commits[k].w.source == Source::session(1, 0)
    }

    fn valid(&self, k: usize) -> bool {
        !self.invalid.contains(&k)
    }

    /// Another held part writes into a record `p` creates (`Supersede::Records`).
    fn blocked(&self, x: &SNode, p: usize) -> bool {
        self.rule == Supersede::Records && !self.created[p].is_empty() && x.held.iter().any(|&o| o != p && crdt_model::supersede::writes_into(&self.commits[o].delta, &self.created[p]))
    }

    fn supersedes(&mut self, q: usize, p: usize) -> bool {
        if let Some(&b) = self.sup.get(&(q, p)) {
            return b;
        }
        let (qf, pf) = (&self.commits[q].delta, &self.commits[p].delta);
        let b = match self.rule {
            Supersede::Records => crdt_model::supersede::shares(qf, pf),
            _ => crdt_model::supersede::supersedes(qf, pf),
        };
        self.sup.insert((q, p), b);
        b
    }

    fn state(&self, x: &SNode) -> Option<Frag> {
        let mut s = None;
        for &k in x.held.iter().filter(|&&k| self.valid(k)) {
            crdt_model::gen::apply(&mut s, self.commits[k].delta.clone());
        }
        s
    }

    /// Drops each held part a held valid later part supersedes, forgotten.
    fn settle(&mut self, x: &mut SNode) {
        loop {
            let mut moved = false;
            for p in x.held.clone() {
                if !self.author(p) || !self.valid(p) {
                    continue;
                }
                let cands: Vec<usize> = x.held.iter().copied().filter(|&q| self.author(q) && self.valid(q) && self.commits[q].w.ts > self.commits[p].w.ts).collect();
                if !cands.into_iter().any(|q| self.supersedes(q, p)) || self.blocked(x, p) {
                    continue;
                }
                x.held.remove(&p);
                self.n.fired += 1;
                moved = true;
            }
            if !moved {
                return;
            }
        }
    }

    /// A held part fell at `x`: it asks its peers for all they hold again.
    fn fall(&mut self, x: &mut SNode) {
        if self.rule != Supersede::NoAsk {
            x.offered.clone_from(&x.held);
            self.n.asked += 1;
        }
    }

    /// Commit `k` offered to node `x`: taken unless held. Whether `x`'s holding moved.
    fn receive(&mut self, x: &mut SNode, k: usize) -> bool {
        x.offered.insert(k);
        if x.held.contains(&k) {
            return false;
        }
        let before = x.held.clone();
        x.received.insert(k);
        x.held.insert(k);
        self.settle(x);
        x.held != before
    }

    /// What `b` holds that was not offered `x`.
    fn news(x: &SNode, b: &SNode) -> Vec<usize> {
        b.held.iter().copied().filter(|k| !x.offered.contains(k)).collect()
    }
}

fn supersede_world(seed: u64, ty: &Ty, rule: Supersede, n: &mut SCounts) -> Result<(), String> {
    let mut r = Rng(seed | 1);
    let mut w = SWorld { commits: Vec::new(), created: Vec::new(), invalid: Default::default(), rule, n, sup: Default::default() };
    let mut ws: Vec<Writer> = (1..=3).map(|i| Writer::new(Source::session(i, 0), 1 << 16, 0)).collect();
    let mut nodes: Vec<SNode> = vec![SNode::default(); 4];
    let mut removed = false;
    for step in 0..60 {
        match r.below(10) {
            0..=4 => {
                let i = if r.chance(1, 2) { 0 } else { 1 + r.below(2) };
                // the author stops a while before the end, so others' last writes stand
                if i == 0 && (removed || step >= 40) {
                    continue;
                }
                let st = w.state(&nodes[i]);
                // a clock read, past every stamp the node holds
                let t = nodes[i].received.iter().map(|&k| w.commits[k].w.ts + 1).max().unwrap_or(0).max(ws[i].ts + 1).max((step as u64 * 8 + r.below(24) as u64) << 16);
                let before = ws[i].clone();
                ws[i].next_commit(t);
                // the author rewrites map entries afresh half the time: each a record of its own
                // the author rewrites map entries afresh now and then, each a record of its own; writers mostly
                // write into live entries
                let live = match st.as_ref().and_then(|s| s.slot(ty.enc())) {
                    Some(Frag::Map { entries, .. }) => ops::live_entries(entries).into_iter().map(|(_, ids)| (entries.clone(), ids)).collect(),
                    _ => Vec::new(),
                };
                let op = match ty {
                    Ty::Map(_, vt) if i == 0 && r.chance(1, 3) => {
                        let k = random_value(&mut r, &Ty::Register, 1);
                        Some(ops::map_put_new(&mut ws[i], vt, &k, &random_value(&mut r, vt, 1)))
                    }
                    Ty::Map(_, vt) if !live.is_empty() && r.chance(4, 5) => {
                        let (entries, ids) = &live[r.below(live.len())];
                        random_op(&mut r, &mut ws[i], vt, ops::key_state(entries, ids).as_ref()).map(|d| Frag::Map { c: Default::default(), entries: ops::key_writes(entries, ids, d) })
                    }
                    _ => random_op(&mut r, &mut ws[i], ty, st.as_ref()),
                };
                match op {
                    Some(d) => {
                        w.created.push(crdt_model::supersede::created(&d));
                        w.commits.push(crdt_model::gen::Commit { w: ws[i].clone(), delta: d });
                        let k = w.commits.len() - 1;
                        w.receive(&mut nodes[i], k);
                    }
                    None => ws[i] = before,
                }
            }
            5..=8 => {
                // a reaches what b holds that was not offered it
                let a = r.below(4);
                let b = (a + 1 + r.below(3)) % 4;
                let mut x = std::mem::take(&mut nodes[a]);
                let new = SWorld::news(&x, &nodes[b]);
                for _ in 0..1 + r.below(3) {
                    if !new.is_empty() {
                        w.receive(&mut x, new[r.below(new.len())]);
                    }
                }
                nodes[a] = x;
            }
            // in about half the runs
            _ if !removed && step > 10 && r.chance(1, 8) => {
                let by = 2 + r.below(2);
                w.invalid = (0..w.commits.len()).filter(|&k| w.author(k) && !nodes[by].received.contains(&k)).collect();
                removed = true;
                for x in nodes.iter_mut() {
                    if x.held.iter().any(|k| w.invalid.contains(k)) {
                        w.fall(x);
                    }
                    w.settle(x);
                }
            }
            _ => {}
        }
    }
    // every body spread
    for _ in 0..50 {
        let mut moved = false;
        for a in 0..4 {
            for b in 0..4 {
                let mut x = std::mem::take(&mut nodes[a]);
                for k in SWorld::news(&x, &nodes[b]) {
                    moved |= w.receive(&mut x, k);
                }
                nodes[a] = x;
            }
        }
        if !moved {
            break;
        }
    }
    let mut all = None;
    for k in (0..w.commits.len()).filter(|&k| w.valid(k)) {
        crdt_model::gen::apply(&mut all, w.commits[k].delta.clone());
    }
    let want = all.and_then(|s| s.read());
    for (i, x) in nodes.iter().enumerate() {
        let got = w.state(x).and_then(|s| s.read());
        if got != want {
            return Err(format!("seed {seed}, node {i} ({rule:?}): reads {got:?}, the join {want:?}; held {:?}", x.held));
        }
    }
    Ok(())
}

#[test]
fn superseded_parts_change_no_read() {
    let small = Ty::Struct([(1, Ty::Register), (2, Ty::Text), (3, Ty::List(Box::new(Ty::Register))), (4, Ty::Map(Box::new(Ty::Register), Box::new(Ty::Register)))].into_iter().collect());
    let entries = Ty::Map(Box::new(Ty::Register), Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Register)].into_iter().collect())));
    let types = [small, entries, kitchen_sink(), Ty::Map(Box::new(Ty::Register), Box::new(Ty::Register)), Ty::List(Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Text)].into_iter().collect())))];
    let seeds = 0..300u64;
    let mut n = SCounts::default();
    for seed in seeds.clone() {
        supersede_world(seed, &types[(seed % 5) as usize], Supersede::Full, &mut n).unwrap();
    }
    println!("{n:?} over {} seeds", seeds.end);
    assert!(n.fired >= 300 && n.asked > 0, "the rule fires and falls ask again: {n:?}");
    // each is needed: weaker, the same seeds find a difference
    for weaker in [Supersede::Records, Supersede::NoAsk] {
        let found = seeds.clone().find(|&seed| supersede_world(seed, &types[(seed % 5) as usize], weaker, &mut SCounts::default()).is_err());
        assert!(found.is_some(), "{weaker:?} passes every seed");
        println!("{weaker:?} fails at seed {found:?}");
    }
}

