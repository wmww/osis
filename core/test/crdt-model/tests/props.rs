//! Property tests of spec/crdt.md §1-§9 (list: notes/crdt.md, Reference model) against the reference model.
use crdt_model::death;
use crdt_model::gen::{kitchen_sink, random_op, random_value, Rng};
use crdt_model::ops::{self, Ty, Writer};
use crdt_model::received::Received;
use crdt_model::stamp::{Dot, Source};
use crdt_model::state::{Content, Frag};
use crdt_model::value::Value;
use crdt_model::wire::{decode_delta, decode_snapshot, encode_delta, encode_snapshot, sources_of, Ctx};
use proptest::prelude::*;

/// Encode a delta, check the round trip and canonical re-encoding, return the decoded fragment.
fn roundtrip(f: &Frag, w: &Writer) -> Frag {
    let mut cx = Ctx::new(w.ts, w.source.clone(), w.lo);
    let bytes = encode_delta(f, [7; 16], &mut cx);
    // decoded as a writer's delta: range and writer-only rules checked (§2.3, §3.3 rule 7)
    let mut cx2 = Ctx::writer(w.ts, w.source.clone(), w.lo, w.hi());
    let g = decode_delta(&bytes, &mut cx2).expect("decodes");
    let mut cx3 = Ctx::new(w.ts, w.source.clone(), w.lo);
    let bytes2 = encode_delta(&g, [7; 16], &mut cx3);
    assert_eq!(bytes, bytes2, "re-encoding is byte-identical");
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
    let mut cx3 = Ctx::new(1 << 40, Source::session(250, 0), 1);
    assert_eq!(encode_snapshot(&g, &fr2, [3; 16], &mut cx3), bytes, "snapshot re-encodes byte-identically");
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

/// §4.2: a commit whose every write lies below the state's root reset leaves nothing in it. Its sequence records go
/// with their writes, and what anchors at them sits at a virtual anchor (§6.1), so holding the commit and pruning it
/// equals never having held it: a record with no write equals a virtual anchor.
fn pruned_commit_leaves_nothing(seed: u64, ty: &Ty) {
    let mut r = Rng(seed | 1);
    let mut ws: Vec<Writer> = (0..3u8).map(|i| Writer::new(Source::session(i + 1, 0), 1 << 16, 0)).collect();
    let mut states: Vec<Option<Frag>> = vec![None, None, None];
    let mut commits: Vec<Frag> = Vec::new();
    for round in 0..8u64 {
        for i in 0..3 {
            // each writer has seen a random part of what was written
            for c in &commits {
                if r.chance(1, 3) {
                    apply(&mut states[i], c.clone());
                }
            }
            let w = &mut ws[i];
            let t = (((round * 10 + r.below(10) as u64 + 1) << 16) + i as u64).max(w.ts + 1);
            let before = w.clone();
            w.next_commit(t);
            let d = if r.chance(1, 5) { Some(ops::replace(w, ty, &random_value(&mut r, ty, 0))) } else { random_op(&mut r, w, ty, states[i].as_ref()) };
            let Some(d) = d else {
                *w = before;
                continue;
            };
            apply(&mut states[i], d.clone());
            commits.push(d);
        }
    }
    let join_all = |skip: Option<usize>| {
        let mut st = None;
        for (_, c) in commits.iter().enumerate().filter(|(k, _)| Some(*k) != skip) {
            apply(&mut st, c.clone());
        }
        st
    };
    let Some(all) = join_all(None) else { return };
    let Some(root) = all.reset() else { return };
    for (k, c) in commits.iter().enumerate() {
        if c.all_max().is_some_and(|m| m < root) {
            let without = join_all(Some(k)).unwrap_or_else(|| Frag::empty(0));
            assert_eq!(snapshot(&without), snapshot(&all), "commit {k} pruned whole leaves nothing");
            assert_eq!(without.read(), all.read());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(64), .. ProptestConfig::default() })]

    #[test]
    fn pruned_commits_leave_nothing(seed in any::<u64>()) {
        let tys = [Ty::Text, Ty::List(Box::new(Ty::Struct([(1, Ty::Register), (2, Ty::Text)].into_iter().collect()))), Ty::Map(Box::new(Ty::Register), Box::new(Ty::Text)), kitchen_sink()];
        pruned_commit_leaves_nothing(seed, &tys[(seed % 4) as usize]);
    }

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

    /// §4.7: with nothing expired, a state holds no value-less write (removals and deleted chars are none).
    #[test]
    fn no_valueless_write_without_expiry(seed in any::<u64>()) {
        for ty in [if seed % 2 == 0 { kitchen_sink() } else { Ty::Text }] {
            if let Some(f) = converge(seed, &ty, 3, 6, true, false) {
                prop_assert!(death::valueless(&f).is_empty(), "{:?}", death::valueless(&f));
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
    fn single_writer_text_matches_sequential_model(seed in any::<u64>()) {
        let mut r = Rng(seed | 1);
        let mut w = Writer::new(Source::session(1, 0), 1 << 16, 1);
        let mut st: Option<Frag> = None;
        let mut model: Vec<char> = Vec::new();
        for k in 0..40u64 {
            w.next_commit(((k + 2) << 16) + 1);
            let n = model.len();
            match r.below(3) {
                0 => {
                    let s: String = (0..1 + r.below(4)).map(|_| (b'a' + r.below(6) as u8) as char).collect();
                    let at = r.below(n + 1);
                    let d = ops::seq_insert(&mut w, st.as_ref(), true, at, s.chars().map(Content::Char).collect());
                    let d = roundtrip(&d, &w);
                    apply(&mut st, d);
                    for (i, c) in s.chars().enumerate() {
                        model.insert(at + i, c);
                    }
                }
                1 if n > 0 => {
                    let from = r.below(n);
                    let len = (1 + r.below(3)).min(n - from);
                    let d = ops::seq_delete(&mut w, st.as_ref().unwrap(), from, len).unwrap();
                    let d = roundtrip(&d, &w);
                    apply(&mut st, d);
                    model.drain(from..from + len);
                }
                2 if n > 1 => {
                    let from = r.below(n);
                    let len = (1 + r.below(3)).min(n - from);
                    let after = r.below(n - len + 1);
                    let d = ops::seq_move(&mut w, st.as_ref().unwrap(), from, len, after).unwrap();
                    let d = roundtrip(&d, &w);
                    apply(&mut st, d);
                    let moved: Vec<char> = model.drain(from..from + len).collect();
                    for (i, c) in moved.into_iter().enumerate() {
                        model.insert(after + i, c);
                    }
                }
                _ => {}
            }
            let got = st.as_ref().and_then(|s| s.read()).unwrap_or(Value::Str(String::new()));
            prop_assert_eq!(got, Value::Str(model.iter().collect::<String>()), "after op {}", k);
        }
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
    fn decoder_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..400)) {
        let mut cx = Ctx::new(5 << 16, Source::session(1, 0), 1);
        let _ = decode_delta(&bytes, &mut cx);
        let mut cx = Ctx::writer(5 << 16, Source::session(1, 0), 1, 4);
        let _ = decode_delta(&bytes, &mut cx);
        let mut cx = Ctx::new(5 << 16, Source::session(1, 0), 1);
        let _ = decode_snapshot(&bytes, &mut cx);
    }

    #[test]
    fn mutated_delta_never_panics(seed in any::<u64>(), pos in 0usize..200, byte in any::<u8>()) {
        let ty = kitchen_sink();
        let mut r = Rng(seed | 1);
        let mut w = Writer::new(Source::session(1, 0), 3 << 16, 1);
        let v = random_value(&mut r, &ty, 0);
        let d = ops::create(&mut w, &ty, &v);
        let mut cx = Ctx::new(w.ts, w.source.clone(), w.lo);
        let mut bytes = encode_delta(&d, [1; 16], &mut cx);
        if !bytes.is_empty() {
            let p = pos % bytes.len();
            bytes[p] = byte;
        }
        let mut cx2 = Ctx::writer(w.ts, w.source.clone(), w.lo, w.hi());
        if let Ok(f) = decode_delta(&bytes, &mut cx2) {
            let _ = f.read();
            let mut s = f;
            s.prune(None);
            let _ = snapshot(&s);
        }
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

#[test]
fn worked_examples_from_spec() {
    // FOOBAR + insert x after O2 / move FOO to the end -> BARFOOx (notes/crdt.md, Worked examples)
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    let d = ops::seq_insert(&mut a, None, true, 0, "FOOBAR".chars().map(Content::Char).collect());
    apply(&mut st, d);
    let base = st.clone().unwrap();
    let mut b = Writer::new(Source::session(2, 0), 2 << 16, 1);
    let dx = ops::seq_insert(&mut b, Some(&base), true, 3, vec![Content::Char('x')]);
    a.next_commit(3 << 16);
    let dm = ops::seq_move(&mut a, &base, 0, 3, 3).unwrap();
    let mut s1 = base.clone();
    s1.join(dx.clone());
    s1.join(dm.clone());
    let mut s2 = base.clone();
    s2.join(dm);
    s2.join(dx);
    assert_eq!(s1.read(), Some(Value::Str("BARFOOx".into())));
    assert_eq!(s2.read(), s1.read());

    // concurrent inserts at one anchor: later insert nearer the anchor
    let mut c = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let dy = ops::seq_insert(&mut c, Some(&base), true, 3, vec![Content::Char('y')]);
    let mut b2 = Writer::new(Source::session(2, 0), 2 << 16, 1);
    let dx2 = ops::seq_insert(&mut b2, Some(&base), true, 3, vec![Content::Char('x')]);
    let mut s = base.clone();
    s.join(dy);
    s.join(dx2);
    assert_eq!(s.read(), Some(Value::Str("FOOyxBAR".into())));

    // concurrent moves of one element: later wins, never duplicated
    let mut w = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::seq_insert(&mut w, None, true, 0, "abc".chars().map(Content::Char).collect()));
    let base = st.unwrap();
    let mut p = Writer::new(Source::session(2, 0), 5 << 16, 1);
    let mut q = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let m1 = ops::seq_move(&mut p, &base, 0, 1, 2).unwrap(); // a after c
    let m2 = ops::seq_move(&mut q, &base, 0, 1, 1).unwrap(); // a after b
    let mut s = base.clone();
    s.join(m2);
    s.join(m1);
    assert_eq!(s.read(), Some(Value::Str("bca".into())));

    // cycle: x->y (t=5) and y->x (t=4) concurrently from "xy"
    let mut w = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::seq_insert(&mut w, None, true, 0, "xy".chars().map(Content::Char).collect()));
    let base = st.unwrap();
    let mut p = Writer::new(Source::session(2, 0), 5 << 16, 1);
    let mut q = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let m1 = ops::seq_move(&mut p, &base, 0, 1, 1).unwrap(); // x after y
    let m2 = ops::seq_move(&mut q, &base, 1, 1, 0).unwrap(); // y to the start (before x)
    let mut s = base.clone();
    s.join(m1.clone());
    s.join(m2.clone());
    let mut s2 = base.clone();
    s2.join(m2);
    s2.join(m1);
    assert_eq!(s.read(), s2.read());
    assert_eq!(s.read(), Some(Value::Str("yx".into())));
}

#[test]
fn map_removal_is_final_and_set_semantics() {
    let vt = Ty::Struct([(1, Ty::Register)].into_iter().collect());
    let ty = Ty::Map(Box::new(Ty::Register), Box::new(vt.clone()));
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::map_put(&mut a, None, &vt, &Value::Int(1), &Value::fields(vec![(1, Value::Int(10))])).unwrap());
    let base = st.clone().unwrap();
    // b removes key 1 at t=3; c edits the entry at t=4 (newer): the removal pruned the creation, so the edit
    // stays hidden and the key is gone in either order (§5.6 Live; §1: removal is final)
    let mut b = Writer::new(Source::session(2, 0), 3 << 16, 1);
    let rm = ops::map_remove(&mut b, Some(&base), &Value::Int(1)).unwrap();
    let mut c = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let ed = ops::map_put(&mut c, Some(&base), &vt, &Value::Int(1), &Value::fields(vec![(1, Value::Int(11))])).unwrap();
    let mut s = base.clone();
    s.join(rm.clone());
    assert_eq!(s.read(), Some(Value::map(vec![])));
    s.join(ed.clone());
    assert_eq!(s.read(), Some(Value::map(vec![])), "a newer nested write does not bring the entry back");
    let mut s3 = base.clone();
    s3.join(ed.clone());
    assert_eq!(s3.read(), Some(Value::map(vec![(Value::Int(1), Value::fields(vec![(1, Value::Int(11))]))])), "the stale writer reads its edit until the removal arrives");
    s3.join(rm.clone());
    assert_eq!(s3, s, "converges");
    // a put after seeing the removal creates a new entry (a fresh dot), and the key shows again
    let mut d = Writer::new(Source::session(5, 0), 5 << 16, 1);
    let again = ops::map_put(&mut d, Some(&s), &vt, &Value::Int(1), &Value::fields(vec![(1, Value::Int(12))])).unwrap();
    s.join(again);
    assert_eq!(s.read(), Some(Value::map(vec![(Value::Int(1), Value::fields(vec![(1, Value::Int(12))]))])));
    // older edit (t=2) loses to the removal
    let mut d = Writer::new(Source::session(4, 0), 2 << 16, 1);
    let old = ops::map_put(&mut d, Some(&base), &vt, &Value::Int(1), &Value::fields(vec![(1, Value::Int(9))])).unwrap();
    let mut s2 = base.clone();
    s2.join(old);
    s2.join(rm);
    assert_eq!(s2.read(), Some(Value::map(vec![])));
    assert_eq!(ty.enc(), 7);

    // set: concurrent add of the same value the remover never saw survives
    let st_ty = Ty::Set(Box::new(Ty::Register));
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::set_add(&mut a, None, &Value::Int(5)).unwrap());
    let base = st.unwrap();
    let mut b = Writer::new(Source::session(2, 0), 3 << 16, 1);
    let rm = ops::set_remove(&mut b, Some(&base), &Value::Int(5), &[]).unwrap();
    let mut c = Writer::new(Source::session(3, 0), 2 << 16, 1);
    let add = ops::set_add(&mut c, None, &Value::Int(5)).unwrap();
    let mut s = base.clone();
    s.join(rm);
    s.join(add);
    assert_eq!(s.read(), Some(Value::set(vec![Value::Int(5)])));
    assert_eq!(st_ty.enc(), 6);
}

#[test]
fn expiry_semantics() {
    // §4.7: an expired or purged write has no effect on the read: what it replaced shows again, what it created goes,
    // with others' writes nested in it, and what anchors at its sequence elements sits at their virtual anchors
    let exp = |w: &Writer| { let r = range(w); move |d: &Dot| in_ranges(std::slice::from_ref(&r))(d) };
    let mut old = Writer::new(Source::session(2, 0), 1 << 16, 1);
    let dold = ops::create(&mut old, &Ty::Register, &Value::Int(0));
    let mut a = Writer::new(Source::session(1, 0), 2 << 16, 1);
    let da = ops::create(&mut a, &Ty::Register, &Value::Int(1));
    assert_eq!(held(&[dold.clone(), da.clone()], &|_| false).unwrap().read(), Some(Value::Int(1)));
    for order in [[da.clone(), dold.clone()], [dold.clone(), da.clone()]] {
        assert_eq!(held(&order, &exp(&a)).unwrap().read(), Some(Value::Int(0)), "the replaced write shows again");
    }

    // map: the expired creation takes the entry, another commit's value in it included (§5.6 Live)
    let vt = Ty::Struct([(1, Ty::Register), (2, Ty::Register)].into_iter().collect());
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let put = ops::map_put(&mut a, None, &vt, &Value::Int(7), &Value::fields(vec![(1, Value::Int(1))])).unwrap();
    let mut b = Writer::new(Source::session(2, 0), 2 << 16, 1);
    let edit = ops::map_put(&mut b, Some(&put), &vt, &Value::Int(7), &Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(5))])).unwrap();
    let both = [put.clone(), edit.clone()];
    assert_eq!(held(&both, &|_| false).unwrap().read(), Some(Value::map(vec![(Value::Int(7), Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(5))]))])));
    let never = held(&[edit.clone()], &|_| false);
    assert_eq!(held(&both, &exp(&a)).map(|s| s.read()), never.map(|s| s.read()), "as at a node that never held the creation");
    // a removal's expiry brings the entry back
    let mut c = Writer::new(Source::session(3, 0), 3 << 16, 1);
    let rm = ops::map_remove(&mut c, held(&both, &|_| false).as_ref(), &Value::Int(7)).unwrap();
    let three = [put.clone(), edit.clone(), rm];
    assert_eq!(held(&three, &exp(&c)).unwrap().read(), held(&both, &|_| false).unwrap().read(), "the removed entry shows again");

    // text: an expired insert's chars go; an insert anchored at one of them sits at its virtual anchor (§6.1)
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::seq_insert(&mut a, None, true, 0, "ab".chars().map(Content::Char).collect()));
    let base = st.unwrap();
    let mut x = Writer::new(Source::session(2, 0), 2 << 16, 1);
    let dx = ops::seq_insert(&mut x, Some(&base), true, 1, "xy".chars().map(Content::Char).collect());
    let mut s = base.clone();
    s.join(dx.clone());
    let mut c = Writer::new(Source::session(3, 0), 3 << 16, 1);
    let dz = ops::seq_insert(&mut c, Some(&s), true, 3, vec![Content::Char('z')]);
    let bodies = [base.clone(), dx.clone(), dz.clone()];
    assert_eq!(held(&bodies, &|_| false).unwrap().read(), Some(Value::Str("axyzb".into())));
    assert_eq!(held(&bodies, &exp(&x)).unwrap().read(), Some(Value::Str("abz".into())));
    assert_eq!(held(&bodies, &exp(&x)), held(&[base.clone(), dz.clone()], &|_| false), "as at a node that never held it");
    // a delete's expiry shows the chars again
    let mut d = Writer::new(Source::session(4, 0), 4 << 16, 1);
    let del = ops::seq_delete(&mut d, &base, 0, 1).unwrap();
    assert_eq!(held(&[base.clone(), del.clone()], &|_| false).unwrap().read(), Some(Value::Str("b".into())));
    assert_eq!(held(&[base.clone(), del], &exp(&d)).unwrap().read(), Some(Value::Str("ab".into())));

    // enum: an expired case write leaves the enum absent
    let ty = kitchen_sink();
    let Ty::Struct(fts) = &ty else { unreachable!() };
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let s = ops::create(&mut a, &fts[&5], &Value::Enum(1, Some(Box::new(Value::Int(3)))));
    assert_eq!(held(&[s], &exp(&a)).and_then(|s| s.read()), None);
}

#[test]
fn reset_keeps_newer_writes() {
    // §4.2/§6.1: a replace at t=5 prunes the old content and its records go; a concurrent insert at t=6 anchored into
    // the old content sits at its virtual anchor, after the new content (END order by dot), as at a node that never
    // held the old content.
    let s = |v: &str| v.chars().map(Content::Char).collect::<Vec<_>>();
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::seq_insert(&mut a, None, true, 0, s("abc")));
    let base = st.clone().unwrap();
    a.next_commit(5 << 16);
    let rep = ops::replace(&mut a, &Ty::Text, &Value::Str("xyz".into()));
    let mut b = Writer::new(Source::session(2, 0), 6 << 16, 1);
    let q = ops::seq_insert(&mut b, Some(&base), true, 2, s("q"));
    let mut s1 = base.clone();
    s1.join(rep.clone());
    s1.join(q.clone());
    let mut s2 = base.clone();
    s2.join(q.clone());
    s2.join(rep.clone());
    assert_eq!(s1.read(), Some(Value::Str("xyzq".into())));
    assert_eq!(snapshot(&s1), snapshot(&s2));
    let mut never = rep.clone();
    never.join(q.clone());
    assert_eq!(snapshot(&never), snapshot(&s1), "pruned records equal never-held ones");
    // an older concurrent insert (t=3) loses to the reset, as any older write does
    let mut c = Writer::new(Source::session(3, 0), 3 << 16, 1);
    let old = ops::seq_insert(&mut c, Some(&base), true, 2, s("o"));
    let mut s3 = base.clone();
    s3.join(old);
    s3.join(rep.clone());
    assert_eq!(s3.read(), Some(Value::Str("xyz".into())));
    // a newer undelete of an element whose creation was reset revives the flag but not the content (§5.7)
    let mut d = Writer::new(Source::session(4, 0), 2 << 16, 1);
    let del = ops::seq_delete(&mut d, &base, 1, 1).unwrap();
    let mut with_del = base.clone();
    with_del.join(del);
    assert_eq!(with_del.read(), Some(Value::Str("ac".into())));
    d.next_commit(6 << 16);
    let undel = ops::seq_undelete(&mut d, &base, &[Dot { source: Source::session(1, 0), ctr: 2 }]);
    let mut s4 = with_del.clone();
    s4.join(rep.clone());
    s4.join(undel.clone());
    assert_eq!(s4.read(), Some(Value::Str("xyz".into())));
    let mut s5 = with_del.clone();
    s5.join(undel);
    s5.join(rep);
    assert_eq!(snapshot(&s4), snapshot(&s5));
    // remove_aspect: absent, and every record goes with its writes
    a.next_commit(7 << 16);
    let rm = ops::remove(&mut a, 9);
    s4.join(rm);
    assert_eq!(s4.read(), None);
    assert!(matches!(&s4, Frag::Seq { elems, .. } if elems.is_empty()), "no record without a write");

    // cycle example (notes/crdt.md, Worked examples): acb, A moves a after b (t=5), B moves b after a (t=4): the later move wins -> cba
    let mut w = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::seq_insert(&mut w, None, true, 0, s("acb")));
    let base = st.unwrap();
    let mut p = Writer::new(Source::session(2, 0), 5 << 16, 1);
    let mut q = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let m1 = ops::seq_move(&mut p, &base, 0, 1, 2).unwrap();
    let m2 = ops::seq_move(&mut q, &base, 2, 1, 1).unwrap();
    let mut s1 = base.clone();
    s1.join(m1.clone());
    s1.join(m2.clone());
    let mut s2 = base.clone();
    s2.join(m2);
    s2.join(m1);
    assert_eq!(s1.read(), Some(Value::Str("cba".into())));
    assert_eq!(s1.read(), s2.read());

    // known anomaly (notes/crdt.md, Worked examples): abcd, move b to the end (t=5) and a concurrent insert x after a (t=4) -> acdbx
    let mut w = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::seq_insert(&mut w, None, true, 0, s("abcd")));
    let base = st.unwrap();
    let mut p = Writer::new(Source::session(2, 0), 5 << 16, 1);
    let mut q = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let mv = ops::seq_move(&mut p, &base, 1, 1, 3).unwrap();
    let ins = ops::seq_insert(&mut q, Some(&base), true, 1, s("x"));
    let mut s1 = base.clone();
    s1.join(mv);
    s1.join(ins);
    assert_eq!(s1.read(), Some(Value::Str("acdbx".into())));
}

#[test]
fn register_over_text_reads_its_value() {
    // §4.2, §7: a register write resets older text; the text's records go with their writes, so the text slot adds
    // nothing to the register's embedding and goes, and the position reads the register's value
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut s = ops::create(&mut a, &Ty::Text, &Value::Str("abc".into()));
    s.prune(None);
    let mut b = Writer::new(Source::session(2, 0), 2 << 16, 1);
    s.join(ops::create(&mut b, &Ty::Register, &Value::Int(5)));
    assert!(matches!(s, Frag::Register { .. }), "{s:?}");
    assert_eq!(s.read(), Some(Value::Int(5)));
}

#[test]
fn derived_anchor_outlives_its_register() {
    // §6.1/§4.7: P embedded a register's text and inserted q at one of its chars; once the register's commit expires,
    // q sits at its virtual anchor, as at a node that never held the register.
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let reg = ops::create(&mut a, &Ty::Register, &Value::Str("ab".into()));
    let ra = range(&a);
    let mut text = crdt_model::embed::embed(&reg, 9).unwrap();
    text.prune(None);
    assert_eq!(text.read(), Some(Value::Str("ab".into())));
    let mut b = Writer::new(Source::session(2, 0), 2 << 16, 1);
    let q = ops::seq_insert(&mut b, Some(&text), true, 1, vec![Content::Char('q')]);
    let p = held(&[text.clone(), q.clone()], &|_| false).unwrap();
    assert_eq!(p.read(), Some(Value::Str("aqb".into())));
    let gone = held(&[reg.clone(), q.clone()], &in_ranges(std::slice::from_ref(&ra))).unwrap();
    assert_eq!(gone.read(), Some(Value::Str("q".into())));
    assert_eq!(snapshot(&gone), snapshot(&held(&[q.clone()], &|_| false).unwrap()));
    // and a later register write by a new app still resets everything older, q included
    let mut p = p;
    let mut c = Writer::new(Source::session(3, 0), 3 << 16, 1);
    p.join(ops::create(&mut c, &Ty::Register, &Value::Str("zz".into())));
    assert_eq!(p.read(), Some(Value::Str("zz".into())));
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
/// (the snapshot dropped deleted chars, spec/crdt.md §3.3 rule 5: an undelete's copy fills the read, not the creation's copy).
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

#[test]
fn list_delete_is_an_element_reset() {
    // §5.7 Live: B deletes element 0 at t=5 while C writes a field into it at t=6; the element stays deleted (the
    // reset is above its creation), C's write stays in the state hidden and travels in snapshots, so a bootstrapped
    // node holds the same; an older nested write (t=4) is dropped.
    let et = Ty::Struct([(1, Ty::Register), (2, Ty::Register)].into_iter().collect());
    let ty = Ty::List(Box::new(et.clone()));
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::create(&mut a, &ty, &Value::List(vec![Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(2))])])));
    let base = st.clone().unwrap();
    let mut b = Writer::new(Source::session(2, 0), 5 << 16, 1);
    let del = roundtrip(&ops::seq_delete(&mut b, &base, 0, 1).unwrap(), &b);
    let mut c = Writer::new(Source::session(3, 0), 6 << 16, 1);
    let newer = roundtrip(&ops::seq_set_elem(&mut c, &base, &et, 0, &Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(9))])).unwrap(), &c);
    let mut d = Writer::new(Source::session(4, 0), 4 << 16, 1);
    let older = roundtrip(&ops::seq_set_elem(&mut d, &base, &et, 0, &Value::fields(vec![(1, Value::Int(7)), (2, Value::Int(2))])).unwrap(), &d);
    let mut s1 = base.clone();
    s1.join(del.clone());
    assert_eq!(s1.read(), Some(Value::List(vec![])));
    s1.join(older.clone());
    assert_eq!(s1.read(), Some(Value::List(vec![])), "older nested write loses to the reset");
    s1.join(newer.clone());
    assert_eq!(s1.read(), Some(Value::List(vec![])), "a newer nested write does not revive the element");
    let mut only = base.clone();
    only.join(newer.clone());
    assert_eq!(only.read(), Some(Value::List(vec![Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(9))])])), "the stale writer reads its edit until the delete arrives");
    only.join(del.clone());
    assert_eq!(only, s1);
    let mut s2 = base.clone();
    s2.join(newer.clone());
    s2.join(older.clone());
    s2.join(del.clone());
    assert_eq!(snapshot(&s1), snapshot(&s2));
    // a bootstrapped node reads the same: A's snapshot carries C's write
    let (g, _) = snapshot_transfer(&s1, &Received::default(), &[]);
    let mut fresh: Option<Frag> = None;
    apply(&mut fresh, g);
    assert_eq!(fresh.as_ref().unwrap().read(), s1.read());
    assert_eq!(snapshot(fresh.as_ref().unwrap()), snapshot(&s1));
    // the deleted element's body is covered by the snapshot only if joining it changes nothing
    let mut again = fresh.clone().unwrap();
    again.join(newer);
    assert_eq!(snapshot(&again), snapshot(&s1), "covered: the newer write is already in the snapshot");
    // an expired list creation takes the element, others' values in it included (§4.7, §5.7 Live), in either order
    let mut e = Writer::new(Source::session(5, 0), 7 << 16, 1);
    let later = ops::seq_set_elem(&mut e, &base, &et, 0, &Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(3))])).unwrap();
    assert_eq!(held(&[base.clone(), later.clone()], &|_| false).unwrap().read(), Some(Value::List(vec![Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(3))])])));
    for order in [[base.clone(), later.clone()], [later.clone(), base.clone()]] {
        assert_eq!(held(&order, &in_ranges(&[range(&a)])).and_then(|s| s.read()), held(&[later.clone()], &|_| false).and_then(|s| s.read()), "as at a node that never held the creation");
    }
}

#[test]
fn decoder_rejects_writer_rule_violations() {
    use crdt_model::stamp::Stamp;
    let own = Source::session(1, 0);
    let ts = 3 << 16;
    let enc = |f: &Frag| encode_delta(f, [1; 16], &mut Ctx::new(ts, own.clone(), 5));
    // own stamp outside [lo, hi)
    let f = Frag::Register { reset: None, write: Some((Stamp::new(ts, own.clone(), 7), Value::Int(1))) };
    assert!(decode_delta(&enc(&f), &mut Ctx::writer(ts, own.clone(), 5, 6)).is_err());
    // in range, but a register value is a commit-level write: the delta stamp, counter lo (§2.3)
    assert!(decode_delta(&enc(&f), &mut Ctx::writer(ts, own.clone(), 5, 8)).is_err());
    let at_lo = Frag::Register { reset: None, write: Some((Stamp::new(ts, own.clone(), 5), Value::Int(1))) };
    assert!(decode_delta(&enc(&at_lo), &mut Ctx::writer(ts, own.clone(), 5, 8)).is_ok());
    assert!(decode_delta(&enc(&f), &mut Ctx::new(ts, own.clone(), 5)).is_ok(), "a snapshot context checks no range");
    // a foreign stamp in a writer's delta
    let f = Frag::Register { reset: None, write: Some((Stamp::new(2 << 16, Source::session(2, 0), 1), Value::Int(1))) };
    assert!(decode_delta(&enc(&f), &mut Ctx::writer(ts, own.clone(), 5, 6)).is_err());
    assert!(decode_delta(&enc(&f), &mut Ctx::new(ts, own.clone(), 5)).is_ok());
    // a run of own elements reaching hi, though its first dot is below lo (§2.3)
    let flags = |n: u64| {
        let el = || crdt_model::state::SeqElem { created: None, content: Content::None, pos: vec![], deleted: Some((Stamp::new(ts, own.clone(), 5), true)), undel: None };
        let elems = (0..n).map(|i| (Dot { source: own.clone(), ctr: 3 + i }, el())).collect();
        enc(&Frag::Seq { text: true, c: Default::default(), elems })
    };
    assert!(decode_delta(&flags(2), &mut Ctx::writer(ts, own.clone(), 5, 6)).is_ok());
    assert!(decode_delta(&flags(4), &mut Ctx::writer(ts, own.clone(), 5, 6)).is_err());
    // a run carrying no write is no record, in a snapshot too (§3.3 rule 7)
    let empty = (0..2).map(|i| (Dot { source: Source::session(2, 0), ctr: 3 + i }, crdt_model::state::SeqElem::write(Content::None, vec![], None))).collect();
    assert!(decode_delta(&enc(&Frag::Seq { text: true, c: Default::default(), elems: empty }), &mut Ctx::new(ts, own.clone(), 5)).is_err());
    // set elements created by one delta
    let mut elems = std::collections::BTreeMap::new();
    let reg = |v: i64| Some(Box::new(Frag::Register { reset: None, write: Some((Stamp::new(ts, own.clone(), 5), Value::Int(v))) }));
    elems.insert(Dot { source: own.clone(), ctr: 5 }, crdt_model::state::Elem { reset: None, frag: reg(1), gone: None });
    elems.insert(Dot { source: own.clone(), ctr: 6 }, crdt_model::state::Elem { reset: None, frag: reg(2), gone: None });
    let f = Frag::Set { c: Default::default(), elems };
    assert!(decode_delta(&enc(&f), &mut Ctx::writer(ts, own.clone(), 5, 7)).is_ok());
    let mut w = Writer::new(own.clone(), ts, 5);
    let d = ops::create(&mut w, &Ty::Set(Box::new(Ty::Register)), &Value::set(vec![Value::Int(1), Value::Int(2)]));
    assert!(decode_delta(&enc(&d), &mut Ctx::writer(ts, own.clone(), 5, w.hi())).is_ok());
    // an undelete flag in a list run, and a posw order violation, are rejected
    let mut w = Writer::new(own.clone(), ts, 1);
    let et = Ty::Register;
    let mut st: Option<Frag> = None;
    apply(&mut st, ops::create(&mut w, &Ty::List(Box::new(et)), &Value::List(vec![Value::Int(1), Value::Int(2)])));
    let base = st.unwrap();
    let mut b = Writer::new(Source::session(2, 0), 4 << 16, 1);
    let del = ops::seq_delete(&mut b, &base, 0, 1).unwrap();
    let mut bytes = encode_delta(&del, [1; 16], &mut Ctx::new(b.ts, b.source.clone(), b.lo));
    assert!(decode_delta(&bytes, &mut Ctx::writer(b.ts, b.source.clone(), b.lo, b.hi())).is_ok());
    // flip the flag byte (CBOR true 0xf5 -> false 0xf4)
    let p = bytes.iter().rposition(|x| *x == 0xf5).unwrap();
    bytes[p] = 0xf4;
    assert!(decode_delta(&bytes, &mut Ctx::writer(b.ts, b.source.clone(), b.lo, b.hi())).is_err());
}

/// spec/crdt.md §2.2, §7: an embedded character sorts right after the register write it embeds, so a reset
/// above the write removes its characters too, in any delivery order.
#[test]
fn embedded_chars_order_right_after_their_write() {
    use crdt_model::stamp::{Dot, Stamp};
    use crdt_model::state::{Anchor, Composite, SeqElem};
    use std::collections::BTreeMap;
    let t0 = 1000u64 << 16;
    let st = |n: u8, c: u64| Stamp::new(t0, Source::session(n, 0), c);
    let s = st(1, 5);
    let reg = Frag::Register { reset: None, write: Some((s.clone(), Value::Str("ab".into()))) };
    let reset = Frag::Register { reset: Some(st(9, 1)), write: None };
    let d2 = Dot { source: Source::Derived(Box::new(s.dot.clone())), ctr: 2 };
    let ti = st(4, 1);
    let mut el = BTreeMap::new();
    el.insert(ti.dot.clone(), SeqElem::new(ti.clone(), Anchor::Dot(d2), Content::Char('x')));
    let text = Frag::Seq { text: true, c: Composite::default(), elems: el };
    let run = |order: &[&Frag]| {
        let mut a = Frag::empty(0);
        for f in order {
            a.join((*f).clone());
        }
        a
    };
    let a = run(&[&reg, &text, &reset]);
    let b = run(&[&reset, &reg, &text]);
    let c = run(&[&text, &reset, &reg]);
    assert_eq!(a, b);
    assert_eq!(a, c);
}

/// spec/crdt.md §5.7: a text element's char is one register over its creation and flag writes, so a delete
/// stamped below the creation (forged) loses to it: a node that joined the bodies and one booted
/// from a snapshot taken before a reset between them read alike. A delete above the creation
/// (honest) hides it as before.
#[test]
fn text_flag_below_creation_loses() {
    use crdt_model::stamp::Stamp;
    use crdt_model::state::{Anchor, Composite, SeqElem};
    use std::collections::BTreeMap;
    let st = |t: u64, n: u8| Stamp::new(t << 16, Source::session(n, 0), 1);
    let text = |reset: Option<Stamp>, el: Option<(Dot, SeqElem)>| Frag::Seq { text: true, c: Composite { reset, ..Composite::default() }, elems: el.into_iter().collect::<BTreeMap<_, _>>() };
    let check = |c: Stamp, del: Stamp, r: Stamp, want: &str| {
        let created = text(None, Some((c.dot.clone(), SeqElem::new(c.clone(), Anchor::Head, Content::Char('a')))));
        let deleted = text(None, Some((c.dot.clone(), SeqElem::flag(del, true, None))));
        let reset = text(Some(r), None);
        let mut held = Frag::empty(0);
        held.join(created);
        held.join(deleted);
        let cx = || Ctx::new(1 << 40, Source::session(250, 0), 1);
        let fr: Vec<(Source, u64)> = sources_of(&held, &mut cx()).into_iter().map(|s| (s, 1)).collect();
        let (mut booted, _) = decode_snapshot(&encode_snapshot(&held, &fr, [3; 16], &mut cx()), &mut cx()).expect("snapshot decodes");
        for f in [&mut held, &mut booted] {
            f.join(reset.clone());
            assert_eq!(f.read(), Some(Value::Str(want.into())), "{f:?}");
        }
    };
    check(st(5, 1), st(2, 9), st(3, 8), "a");
    check(st(2, 1), st(5, 9), st(3, 8), "");
    // a tie (the delta stamp of the commit whose first creation it is): the flag wins
    check(st(5, 1), st(5, 1), st(3, 8), "");
}

/// spec/crdt.md §3.3 rule 3, rule 7, §7 Canonical form: the decoder rejects a register reset below the
/// root, runs that are not maximal, and `Slots` slots that are empty or add nothing to the
/// register's embedding; the canonical forms decode.
#[test]
fn decoder_rejects_rule_7_strict() {
    use crdt_model::cbor::{encode, Item};
    use crdt_model::stamp::Stamp;
    use crdt_model::state::Composite;
    use std::collections::BTreeMap;
    let own = Source::session(1, 0);
    let ts = 3 << 16;
    let wcx = |hi: u64| Ctx::writer(ts, own.clone(), 1, hi);
    let enc = |f: &Frag| encode_delta(f, [1; 16], &mut Ctx::new(ts, own.clone(), 1));
    // a register reset at the root, and below it
    let reg = Frag::Register { reset: Some(Stamp::new(ts, own.clone(), 1)), write: None };
    assert!(decode_delta(&enc(&reg), &mut wcx(2)).is_ok());
    let nested = Frag::Struct { c: Composite::default(), fields: BTreeMap::from([(1, reg.clone())]) };
    assert!(decode_delta(&enc(&nested), &mut wcx(2)).is_err());
    // two chars created by one commit, the second anchored at the first: one run, never two
    let i = |n: i64| Item::Int(n);
    let a = |v: Vec<Item>| Item::Array(v);
    let delta = |runs: Vec<Item>| encode(&a(vec![Item::Bytes(vec![1; 16]), a(vec![]), a(vec![]), a(vec![i(9), a(vec![]), a(vec![]), a(runs)])]));
    let run = |dot: i64, n: i64, anchor: i64, text: &str| a(vec![i(dot), i(n), a(vec![i(anchor), a(vec![a(vec![i(0), i(n)])])]), Item::Text(text.into()), a(vec![]), a(vec![])]);
    assert!(decode_delta(&delta(vec![run(1, 2, 0, "ab")]), &mut wcx(3)).is_ok());
    assert!(decode_delta(&delta(vec![run(1, 1, 0, "a"), run(2, 1, 1, "b")]), &mut wcx(3)).is_err());
    // the second anchored elsewhere (HEAD): two runs are canonical
    assert!(decode_delta(&delta(vec![run(1, 1, 0, "a"), run(2, 1, 0, "b")]), &mut wcx(3)).is_ok());
    // a snapshot's `Slots`: a set slot equal to the register's embedding adds nothing
    let s = Stamp::new(ts, Source::session(2, 0), 1);
    let r = Frag::Register { reset: None, write: Some((s.clone(), Value::Str("x".into()))) };
    let slots = |set: Frag| Frag::Slots { reg: Some(Box::new(r.clone())), slots: BTreeMap::from([(6u8, set)]) };
    let snap = |f: &Frag| encode_snapshot(f, &[], [0; 16], &mut Ctx::new(1 << 40, Source::session(250, 0), 1));
    let dec = |b: &[u8]| decode_snapshot(b, &mut Ctx::new(1 << 40, Source::session(250, 0), 1));
    let bare = Frag::Set { c: Composite { reset: Some(s.clone()), w: None }, elems: BTreeMap::new() };
    assert!(dec(&snap(&slots(bare))).is_err());
    let mut w = Writer::new(Source::session(3, 0), 4 << 16, 1);
    let set = ops::create(&mut w, &Ty::Set(Box::new(Ty::Register)), &Value::set(vec![Value::Int(1)]));
    let mut joined = Frag::empty(0);
    joined.join(r.clone());
    joined.join(set);
    assert!(matches!(joined, Frag::Slots { .. }), "{joined:?}");
    assert!(dec(&snap(&joined)).is_ok());
}

/// spec/crdt.md §3.2 (set elements), §5.5: a set element of a struct type is one register holding the
/// whole value; the decoder rejects a set or bag element whose fragment is not a register.
#[test]
fn set_element_is_a_register() {
    use crdt_model::state::{Composite, Elem};
    use std::collections::BTreeMap;
    let own = Source::session(1, 0);
    let ts = 3 << 16;
    let pair = Ty::Struct([(1, Ty::Register), (2, Ty::Register)].into_iter().collect());
    let v = Value::fields(vec![(1, Value::Int(1)), (2, Value::Int(2))]);
    let mut w = Writer::new(own.clone(), ts, 1);
    let f = ops::create(&mut w, &Ty::Set(Box::new(pair.clone())), &Value::set(vec![v.clone()]));
    let Frag::Set { elems, .. } = &f else { panic!("set") };
    let e = elems.values().next().unwrap();
    assert!(matches!(e.frag.as_deref(), Some(Frag::Register { reset: None, write: Some((_, x)) }) if *x == v));
    let enc = |f: &Frag| encode_delta(f, [1; 16], &mut Ctx::new(ts, own.clone(), 1));
    let wcx = || Ctx::writer(ts, own.clone(), 1, 3);
    assert!(decode_delta(&enc(&f), &mut wcx()).is_ok());
    // the same element as a nested struct fragment
    let mut w = Writer::new(own.clone(), ts, 1);
    let d = w.stamp().dot;
    let nested = ops::create(&mut w, &pair, &v);
    let bad = Frag::Set { c: Composite::default(), elems: BTreeMap::from([(d, Elem { reset: None, frag: Some(Box::new(nested)), gone: None })]) };
    assert!(decode_delta(&enc(&bad), &mut wcx()).is_err());
}

/// spec/crdt.md §3.2 (creation stamps): entry creation `Ci`, §2.1, §8: a snapshot of a commit-form writer's map carries each
/// entry's creation commit, and one of a session's map its writes under the session source with the session's
/// frontier; both round-trip, and a writer's own creations carry no `Ci`.
#[test]
fn snapshot_creations_and_sessions_round_trip() {
    let ty = Ty::Map(Box::new(Ty::Register), Box::new(Ty::Register));
    let v = Value::map(vec![(Value::Int(1), Value::Int(10)), (Value::Int(2), Value::Int(20))]);
    for src in [Source::Commit([9u8; 32]), Source::session(3, 0xa5)] {
        let mut w = Writer { source: src.clone(), ts: 7 << 16, lo: 1, next: 1, keyed: false };
        let f = ops::create(&mut w, &ty, &v);
        let Frag::Map { entries, .. } = &f else { panic!("a map") };
        assert!(entries.values().all(|e| e.created.is_some()), "creations recorded");
        // the writer's own delta: creations implied
        let own = roundtrip(&f, &w);
        assert_eq!(own, f);
        let fr: Vec<(Source, u64)> = if matches!(src, Source::Session(_)) { vec![(src.clone(), w.hi() - 1)] } else { vec![] };
        let bytes = encode_snapshot(&f, &fr, [3; 16], &mut Ctx::new(1 << 40, Source::session(250, 0), 1));
        let (g, gfr) = decode_snapshot(&bytes, &mut Ctx::new(1 << 40, Source::session(250, 0), 1)).expect("decodes");
        assert_eq!(g, f, "creations carried");
        assert_eq!(gfr, fr, "a session's frontier carried");
        assert_eq!(encode_snapshot(&g, &gfr, [3; 16], &mut Ctx::new(1 << 40, Source::session(250, 0), 1)), bytes);
    }
}

/// One container for `element_rule`: creates its one element holding `v`, and edits it to `v`.
struct Holder {
    ty: Ty,
    create: fn(&mut Writer, &Ty, &Value) -> Frag,
    edit: fn(&mut Writer, &Frag, &Ty, &Value) -> Frag,
    /// The container's read with the element reading `v`, or without it.
    read: fn(Option<Value>) -> Option<Value>,
}

#[test]
fn element_rule() {
    // §4.7, §5.6, §5.7 Live: an element shows while its creation is held and not removed, its content present; X's
    // expiry takes the element, Y's writes in it included, as at a node that never held X. Commit X creates the
    // element holding {10}; Y edits it.
    let elem = Ty::Set(Box::new(Ty::Register));
    let set = |v: &[i64]| Value::set(v.iter().map(|x| Value::Int(*x)).collect());
    let holders = [
        Holder {
            ty: Ty::Map(Box::new(Ty::Register), Box::new(elem.clone())),
            create: |w, ty, v| { let Ty::Map(_, vt) = ty else { unreachable!() }; ops::map_put(w, None, vt, &Value::Int(7), v).unwrap() },
            edit: |w, st, ty, v| { let Ty::Map(_, vt) = ty else { unreachable!() }; ops::map_put(w, Some(st), vt, &Value::Int(7), v).unwrap() },
            read: |v| Some(Value::map(v.into_iter().map(|v| (Value::Int(7), v)).collect())),
        },
        Holder {
            ty: Ty::List(Box::new(elem.clone())),
            create: |w, ty, v| ops::create(w, ty, &Value::List(vec![v.clone()])),
            edit: |w, st, ty, v| { let Ty::List(et) = ty else { unreachable!() }; ops::seq_set_elem(w, st, et, 0, v).unwrap() },
            read: |v| Some(Value::List(v.into_iter().collect())),
        },
        // nested: a map entry inside a list element, Y's value two levels into X's element
        Holder {
            ty: Ty::List(Box::new(Ty::Map(Box::new(Ty::Register), Box::new(elem.clone())))),
            create: |w, ty, v| ops::create(w, ty, &Value::List(vec![Value::map(vec![(Value::Int(1), v.clone())])])),
            edit: |w, st, ty, v| { let Ty::List(et) = ty else { unreachable!() }; ops::seq_set_elem(w, st, et, 0, &Value::map(vec![(Value::Int(1), v.clone())])).unwrap() },
            read: |v| Some(Value::List(v.into_iter().map(|v| Value::map(vec![(Value::Int(1), v)])).collect())),
        },
    ];
    for h in &holders {
        let mut x = Writer::new(Source::session(1, 0), 1 << 16, 1);
        let dx = (h.create)(&mut x, &h.ty, &set(&[10]));
        let rx = range(&x);
        let read = |bodies: &[Frag], gone: &[Range]| held(bodies, &in_ranges(gone)).and_then(|s| s.read());
        let with = |edit: &[i64]| -> (Frag, Range) {
            let mut y = Writer::new(Source::session(2, 0), 2 << 16, 1);
            let dy = roundtrip(&(h.edit)(&mut y, &dx, &h.ty, &set(edit)), &y);
            (dy, range(&y))
        };
        // no other write: the element goes at T
        assert_eq!(read(&[dx.clone()], &[rx.clone()]), None, "{:?}: nothing else held", h.ty);
        // Y adds 20: X's expiry takes the element, as at a node that never held X; Y's own T takes the rest
        let (dy, ry) = with(&[10, 20]);
        let both = [dx.clone(), dy.clone()];
        assert_eq!(read(&both, &[]), (h.read)(Some(set(&[10, 20]))));
        assert_eq!(read(&both, &[rx.clone()]), read(&[dy.clone()], &[]), "{:?}: Y's writes go with X's element", h.ty);
        assert_eq!(read(&both, &[rx.clone(), ry.clone()]), None, "{:?}: and nothing is left at Y's own T", h.ty);
        // a snapshot carries none of X's writes: alone it reads as after T; with X's body before T, as before
        let (g, _) = snapshot_transfer(&held(&both, &|_| false).unwrap(), &Received::default(), &[rx.clone()]);
        assert_eq!(g.read(), read(&[dy.clone()], &[]), "{:?}: snapshot before T", h.ty);
        assert_eq!(read(&[g.clone(), dx.clone()], &[]), read(&both, &[]), "{:?}: the body before T", h.ty);
        assert_eq!(read(&[g, dx.clone()], &[rx.clone()]), read(&both, &[rx.clone()]), "{:?}: after T", h.ty);
        // Y only removes 10: durable, the element stays emptied; X's expiry takes it
        let (dy, _) = with(&[]);
        assert_eq!(read(&[dx.clone(), dy.clone()], &[]), (h.read)(Some(set(&[]))), "{:?}: a durable element emptied by removals stays", h.ty);
        assert_eq!(read(&[dx.clone(), dy.clone()], &[rx.clone()]), read(&[dy], &[]), "{:?}", h.ty);
    }
    // `W` writes the value "an empty composite": an expiring `{}` goes at T, and a snapshot carries none of it
    let mut x = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let ty = Ty::Map(Box::new(Ty::Register), Box::new(elem.clone()));
    let s = ops::create(&mut x, &ty, &Value::map(vec![]));
    assert_eq!(s.read(), Some(Value::map(vec![])));
    let rx = range(&x);
    let (g, _) = snapshot_transfer(&s, &Received::default(), &[rx.clone()]);
    assert_eq!(g.read(), None, "the snapshot carries nothing of it");
    assert_eq!(held(&[s], &in_ranges(&[rx])).and_then(|s| s.read()), None);
}

#[test]
fn text_in_an_element_expires_by_writer() {
    // §4.7, §5.6, §5.7 Live: X creates an entry (a map entry, a list element) holding text "ab"; Y adds "cd" to
    // it. Y's expiry takes its chars alone; X's takes the element, Y's chars with it.
    let txt = |v: &str| Value::Str(v.into());
    let holders: [(Ty, fn(Option<Value>) -> Option<Value>); 2] = [
        (Ty::Map(Box::new(Ty::Register), Box::new(Ty::Text)), |v| Some(Value::map(v.into_iter().map(|v| (Value::Int(7), v)).collect()))),
        (Ty::List(Box::new(Ty::Text)), |v| Some(Value::List(v.into_iter().collect()))),
    ];
    for (ty, read) in &holders {
        let put = |w: &mut Writer, st: Option<&Frag>, v: &str| match ty {
            Ty::Map(_, vt) => ops::map_put(w, st, vt, &Value::Int(7), &txt(v)).unwrap(),
            Ty::List(et) => match st {
                None => ops::create(w, ty, &Value::List(vec![txt(v)])),
                Some(st) => ops::seq_set_elem(w, st, et, 0, &txt(v)).unwrap(),
            },
            _ => unreachable!(),
        };
        let mut x = Writer::new(Source::session(1, 0), 1 << 16, 1);
        let dx = put(&mut x, None, "ab");
        let mut y = Writer::new(Source::session(2, 0), 2 << 16, 1);
        let dy = roundtrip(&put(&mut y, Some(&dx), "abcd"), &y);
        let both = [dx.clone(), dy.clone()];
        let after = |gone: &[Range]| held(&both, &in_ranges(gone)).and_then(|s| s.read());
        let empty = |v: Option<Value>| v.filter(|v| *v != read(None).unwrap());
        assert_eq!(after(&[]), read(Some(txt("abcd"))), "{ty:?}");
        assert_eq!(after(&[range(&x)]), held(&[dy.clone()], &|_| false).and_then(|s| s.read()), "{ty:?}: Y's chars go with X's element");
        assert_eq!(after(&[range(&y)]), read(Some(txt("ab"))), "{ty:?}: Y's expiry takes its chars alone");
        assert_eq!(empty(after(&[range(&x), range(&y)])), None, "{ty:?}: both gone, the element goes");
    }
}

#[test]
fn map_dot_records_one_entry() {
    // §5.6: one creation under two keys (forged) with equal payloads: the copy carrying the greater key, in either order
    let mk = |k: i64| ops::map_put(&mut Writer::new(Source::session(3, 0), 1 << 16, 1), None, &Ty::Register, &Value::Int(k), &Value::Int(9)).unwrap();
    for (a, b) in [(mk(1), mk(2)), (mk(2), mk(1))] {
        let mut j = a;
        j.join(b);
        assert_eq!(j.read(), Some(Value::map(vec![(Value::Int(2), Value::Int(9))])));
    }
}

/// How a writer cuts its state into snapshots for a holder granted without history (spec/crdt.md §8 Values,
/// spec/keys.md §17 Granted without history): one lasting snapshot and one expiring snapshot per expiry T.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cut {
    /// Each from the writer's state as it reads now: the lasting one without the expiring writes, each expiring
    /// one restricted to its expiry's writes. A write only an expiring write superseded is in neither.
    Now,
    /// Each as the writer's state reads just before it ends: the lasting one with every expiring write gone,
    /// each expiring one with the writes ending before it gone, restricted to its expiry's writes.
    AsItEnds,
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

/// The snapshots a writer holding `h` writes at clock 0 for a grant without history, by `rule`: the lasting one, then each
/// expiring one with its expiry.
fn cut(h: &[Timed], rule: Cut) -> (Option<Frag>, Vec<(u64, Frag)>) {
    let bodies: Vec<Frag> = h.iter().map(|c| c.delta.clone()).collect();
    let ts: std::collections::BTreeSet<u64> = h.iter().filter_map(|c| c.expires).collect();
    let only = |f: Option<Frag>, t: u64| {
        f.map(|mut f| {
            f.keep_writes(&|d| expiry_of(h, d) == Some(t));
            f.prune(None);
            f
        })
    };
    let lasting = match rule {
        Cut::Now => held(&bodies, &|_| false).map(|mut f| {
            f.remove_gone(&|d| expiry_of(h, d).is_some());
            f
        }),
        Cut::AsItEnds => held(&bodies, &|d| expiry_of(h, d).is_some()),
    };
    let expiring = ts
        .iter()
        .filter_map(|&t| match rule {
            Cut::Now => only(held(&bodies, &|_| false), t),
            Cut::AsItEnds => only(held(&bodies, &|d| expiry_of(h, d).is_some_and(|x| x < t)), t),
        }
        .map(|f| (t, f)))
        .collect();
    (lasting, expiring)
}

/// Snapshots cut by `rule` against the history they are cut from: at every clock `t`, a holder of those snapshots alone
/// (each expiring one dropped at its T) reads what the writer holding the history reads (from now: the current
/// state, and every write that reads again when what superseded it ends); and a node holding the lasting snapshot
/// and any of the expiring deltas reads as one holding those and the lasting deltas (§4.7 Snapshots: as without the
/// others). `Err` names the first difference.
fn cut_reads_as_history(h: &[Timed], rule: Cut, r: &mut Rng) -> Result<(), String> {
    let (lasting, expiring) = cut(h, rule);
    let last_t = h.iter().filter_map(|c| c.expires).max().unwrap_or(0);
    let read = |f: Option<Frag>| f.and_then(|f| f.read());
    for t in 0..=last_t {
        let held_cut: Vec<Frag> = lasting.iter().cloned().chain(expiring.iter().filter(|e| e.0 > t).map(|e| e.1.clone())).collect();
        let (got, want) = (read(held(&held_cut, &|_| false)), read(state_at(h, t)));
        if got != want {
            return Err(format!("{rule:?} at t {t}: the holder granted without history reads {got:?}, the history {want:?}"));
        }
    }
    for _ in 0..4 {
        let some: Vec<&Timed> = h.iter().filter(|c| c.expires.is_some() && r.chance(1, 2)).collect();
        let with_lasting: Vec<Frag> = lasting.iter().cloned().chain(some.iter().map(|c| c.delta.clone())).collect();
        let with_history: Vec<Frag> = h.iter().filter(|c| c.expires.is_none()).chain(some.iter().copied()).map(|c| c.delta.clone()).collect();
        let (got, want) = (read(held(&with_lasting, &|_| false)), read(held(&with_history, &|_| false)));
        if got != want {
            return Err(format!("{rule:?}: the lasting snapshot with {} expiring deltas reads {got:?}, as without the others {want:?}", some.len()));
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

    /// spec/crdt.md §8 Values, spec/keys.md §17 Granted without history (`cut_reads_as_history`): snapshots cut as each
    /// reads just before it ends give the holder granted without history what the history gives, at every clock.
    #[test]
    fn cuts_read_as_history(seed in any::<u64>()) {
        let tys = cut_types();
        let h = timed_history(seed, &tys[(seed % 4) as usize]);
        let r = cut_reads_as_history(&h, Cut::AsItEnds, &mut Rng(seed ^ 7));
        prop_assert!(r.is_ok(), "{}", r.unwrap_err());
    }
}

/// Negative control of `cuts_read_as_history`: snapshots cut from the state as it reads now lose what an
/// expiring write superseded, in every type.
#[test]
fn cut_from_the_state_now_misses_revived_writes() {
    let tys = cut_types();
    for (i, ty) in tys.iter().enumerate() {
        let failed = (0..200u64).map(|s| crdt_model::gen::seed_at(&[s, i as u64])).any(|seed| cut_reads_as_history(&timed_history(seed, ty), Cut::Now, &mut Rng(seed ^ 7)).is_err());
        assert!(failed, "{ty:?}: the control finds no world");
    }
}

/// spec/crdt.md §8 Values (issue's example): "k" put lasting, removed by a delta expiring at 2; a register written
/// lasting at 1, then at 2 expiring at 3, then at 3 expiring at 1: past each T the holder granted without history reads what the history
/// reads, only when each snapshot is cut as it reads just before it ends.
#[test]
fn cut_carries_what_expiring_writes_superseded() {
    let vt = Ty::Struct([(1, Ty::Register)].into_iter().collect());
    let mut a = Writer::new(Source::session(1, 0), 1 << 16, 1);
    let put = ops::map_put(&mut a, None, &vt, &Value::Str("k".into()), &Value::fields(vec![(1, Value::Int(1))])).unwrap();
    let mut b = Writer::new(Source::session(2, 0), 2 << 16, 1);
    let rm = ops::map_remove(&mut b, Some(&put), &Value::Str("k".into())).unwrap();
    let map = [Timed { delta: put, range: range(&a), expires: None }, Timed { delta: rm, range: range(&b), expires: Some(2) }];

    let mut w = [1u8, 2, 3].map(|i| Writer::new(Source::session(i, 0), (i as u64) << 16, 1));
    let reg: Vec<Timed> = [(0, None), (1, Some(3)), (2, Some(1))]
        .into_iter()
        .map(|(i, expires)| Timed { delta: ops::create(&mut w[i], &Ty::Register, &Value::Int(i as i64)), range: range(&w[i]), expires })
        .collect();
    for h in [&map[..], &reg[..]] {
        let mut r = Rng(1);
        assert!(cut_reads_as_history(h, Cut::Now, &mut r).is_err(), "the control misses a revived write");
        cut_reads_as_history(h, Cut::AsItEnds, &mut r).unwrap();
    }
}

/// spec/sync-compaction.md §2 Superseded parts, at nodes that write on what they hold. Node 0, the author, edits
/// few places often; nodes 1 and 2 write too; node 3 only reads. Each node holds what reached it and drops a held
/// part of the author's that a held valid later part supersedes (`supersede::supersedes`). The drop stands while
/// its superseder is held valid or dropped so in turn; else the part is missing again, fetched from a node holding
/// it. Writers build ops on what they hold, parts dropped; once node 2 or 3 removes the author, the author's
/// commits it never received turn invalid. With every body spread, each node reads as the join of every valid
/// commit.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Supersede {
    /// The rule.
    Full,
    /// A part creating records superseded too, while no other held part writes into them, the drop standing
    /// only while none does: a removal of the superseder's entry, written where the part was dropped, leaves
    /// the part's entry live in the full join.
    Records,
    /// A drop standing for good.
    ForGood,
}

#[derive(Default, Clone)]
struct SNode {
    held: std::collections::BTreeSet<usize>,
    /// Each dropped part by its superseder.
    dropped: std::collections::BTreeMap<usize, usize>,
    missing: std::collections::BTreeSet<usize>,
    received: std::collections::BTreeSet<usize>,
}

/// Counts over a run of `supersede_world`.
#[derive(Default, Debug)]
struct SCounts {
    fired: usize,
    fell: usize,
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

    fn settle(&mut self, x: &mut SNode) {
        loop {
            let mut moved = false;
            let falls: Vec<usize> = x
                .dropped
                .iter()
                .filter(|(&p, &q)| self.rule != Supersede::ForGood && (!(x.held.contains(&q) && self.valid(q) || x.dropped.contains_key(&q)) || self.blocked(x, p)))
                .map(|(&p, _)| p)
                .collect();
            for p in falls {
                x.dropped.remove(&p);
                x.missing.insert(p);
                self.n.fell += 1;
                moved = true;
            }
            for p in x.held.clone() {
                if !self.author(p) || !self.valid(p) {
                    continue;
                }
                let cands: Vec<usize> = x.held.iter().copied().filter(|&q| self.author(q) && self.valid(q) && self.commits[q].w.ts > self.commits[p].w.ts).collect();
                let sup = cands.into_iter().filter(|&q| self.supersedes(q, p)).collect::<Vec<_>>().into_iter().max_by_key(|&q| self.commits[q].w.ts);
                let Some(q) = sup else { continue };
                if self.blocked(x, p) {
                    continue;
                }
                x.held.remove(&p);
                x.dropped.insert(p, q);
                self.n.fired += 1;
                moved = true;
            }
            if !moved {
                return;
            }
        }
    }

    /// Commit `k` reaches node `x`: held unless held or dropped there already.
    fn receive(&mut self, x: &mut SNode, k: usize) -> bool {
        if x.held.contains(&k) || x.dropped.contains_key(&k) {
            return false;
        }
        x.received.insert(k);
        x.missing.remove(&k);
        x.held.insert(k);
        self.settle(x);
        true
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
                // a reaches what b holds: a body, or one a holds missing
                let a = r.below(4);
                let b = (a + 1 + r.below(3)) % 4;
                let mut x = std::mem::take(&mut nodes[a]);
                let want: Vec<usize> = x.missing.iter().copied().filter(|k| nodes[b].held.contains(k)).collect();
                let new: Vec<usize> = nodes[b].held.iter().copied().filter(|k| !x.received.contains(k)).collect();
                for k in want {
                    w.receive(&mut x, k);
                }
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
                for k in nodes[b].held.clone() {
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
            return Err(format!("seed {seed}, node {i} ({rule:?}): reads {got:?}, the join {want:?}; missing {:?}", x.missing));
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
    assert!(n.fired >= 300 && n.fell > 0, "the rule fires and drops fall: {n:?}");
    // each is needed: weaker, the same seeds find a difference
    for weaker in [Supersede::Records, Supersede::ForGood] {
        let found = seeds.clone().find(|&seed| supersede_world(seed, &types[(seed % 5) as usize], weaker, &mut SCounts::default()).is_err());
        assert!(found.is_some(), "{weaker:?} passes every seed");
        println!("{weaker:?} fails at seed {found:?}");
    }
}

