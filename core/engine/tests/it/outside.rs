//! Content of a thing outside the node closure (spec/commits.md §4 Outside the node closure,
//! Pending storage): what waits, what is carried, what is fetched again, and what it stores.

use crate::common::upkeep;
use osis_base::{CommitId, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_engine::local_peer::LocalPeer;
use osis_engine::Mutation;
use osis_schema::core_types as ct;
use std::collections::BTreeSet;

fn strong_m(m: &mut Mutation, from: Tid, to: Tid) {
    m.op(from, &ct::HOLDS, PathOp { path: vec![], op: Op::Add(Value::Strong(to)) }).unwrap();
}

/// Peer 0's commit `c` as it sends it to peer 1 (`LocalPeer::package_carried`).
fn give(lp: &mut LocalPeer, c: &CommitId) {
    if let Some(pk) = lp.package_carried(0, 1, c).unwrap() {
        lp.deliver(1, &pk).unwrap();
    }
}

/// Peer 0's commit `c` holding only its parts `keep` picks (by thing).
fn give_parts(lp: &mut LocalPeer, c: &CommitId, keep: impl Fn(Tid) -> bool) {
    let pk = lp.peers[0].engine.package(c).unwrap().unwrap();
    let h = lp.peers[0].engine.header(c).unwrap();
    let b = osis_commit::CommitBlob::decode(&pk.bytes).unwrap();
    let bytes = osis_commit::rewrite(&b, |ai| !keep(h.aspects[ai].tid)).encode();
    lp.peers[1].receive(&bytes, pk.blobs.clone()).unwrap();
}

/// Peer 0 makes X and grants peer 1 read on it; peer 1 holds X by its node thing.
fn base() -> (LocalPeer, Tid) {
    base_n(2).0
}

fn base_n(n: usize) -> ((LocalPeer, Tid), Vec<Tid>) {
    let (mut lp, ps) = crate::flows::accounts(n);
    let e0 = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let x = e0.new_actor_in(&mut m, ps[0]);
    e0.commit(m).unwrap();
    e0.grant(&x, &ps[1], &crate::flows::grant_of(osis_base::Role::Read)).unwrap();
    crate::common::told(&mut lp, 0, 1, x);
    let d1 = lp.peers[1].engine.tid();
    let mut m = Mutation::new();
    strong_m(&mut m, d1, x);
    lp.peers[1].engine.commit(m).unwrap();
    for _ in 0..2 {
        for c in lp.peers[0].engine.commit_ids() {
            give(&mut lp, &c);
        }
    }
    upkeep(&mut lp.peers[1].engine);
    assert!(lp.peers[1].engine.closure_holds(&x));
    ((lp, x), ps)
}

/// Every commit of peer 0's sent whole again where peer 1 pulled anew (what node-sync fetches).
fn pull(lp: &mut LocalPeer) -> bool {
    lp.peers[1].reexamine().unwrap();
    let pulled = !std::mem::take(&mut lp.peers[1].pulled_anew).is_empty();
    if pulled {
        for c in lp.peers[0].engine.commit_ids() {
            give(lp, &c);
        }
    }
    pulled
}

// spec/commits.md §4 Outside the node closure (carried while the node cannot judge the thing's
// sync units), spec/sync-judgement.md §4: writer peer 2 (granted write on X by peer 0)
// makes M (mints W with admin X and X's strong to it, content on W) and D (more content on W). Peer 1
// takes M and D before peer 2's chain and grant: both pend whole (W's record unknown), kept across
// a pass end, and apply whole once the grant comes.
#[test]
fn a_minting_before_its_authors_grant_waits_whole_across_a_pass_end() {
    let reg = crate::common::ak("t:reg.0");
    let tags = crate::common::ak("t:tags.0");
    let tagv = Value::Set([Value::Str("d".into())].into_iter().collect());
    for same_pass in [false, true] {
        let ((mut lp, x), ps) = base_n(3);
        let before: BTreeSet<CommitId> = lp.peers[0].engine.commit_ids().into_iter().collect();
        lp.peers[0].engine.grant(&x, &ps[2], &crate::flows::grant_of(osis_base::Role::Write)).unwrap();
        let grant: Vec<CommitId> = lp.peers[0].engine.commit_ids().into_iter().filter(|c| !before.contains(c)).collect();
        lp.hold_at(2, x);
        lp.sync(0, 2).unwrap();
        let e2 = &mut lp.peers[2].engine;
        assert!(e2.closure_holds(&x));
        let rec = e2.thing_record(x, None);
        let mut m = Mutation::new();
        let w = m.create(rec);
        m.set(w, &reg, &Value::Str("w".into())).unwrap();
        strong_m(&mut m, x, w);
        let mc = e2.commit(m).unwrap().unwrap();
        let mut m = Mutation::new();
        m.set(w, &tags, &tagv).unwrap();
        let d = lp.peers[2].engine.commit(m).unwrap().unwrap();
        // whole, ahead of W's record and peer 2's grant
        for c in [mc, d] {
            let pk = lp.peers[2].engine.package(&c).unwrap().unwrap();
            lp.deliver_any(1, &pk).unwrap();
        }
        assert!(lp.peers[1].engine.pends(&mc) && lp.peers[1].engine.pends(&d), "both wait");
        if !same_pass {
            upkeep(&mut lp.peers[1].engine);
            let e1 = &mut lp.peers[1].engine;
            assert!(e1.pends(&mc) && e1.pends(&d), "W's minting not held: carried, they stay");
        }
        lp.peers[1].pulled_anew.clear();
        for c in &grant {
            give(&mut lp, c);
        }
        let pulled = pull(&mut lp);
        upkeep(&mut lp.peers[1].engine);
        let e1 = &mut lp.peers[1].engine;
        assert!(e1.closure_holds(&w), "same pass {same_pass} (pulled {pulled}): W entered");
        assert_eq!(e1.get(&w, &reg).unwrap(), Some(Value::Str("w".into())), "same pass {same_pass}: M's content");
        assert_eq!(e1.get(&w, &tags).unwrap(), Some(tagv.clone()), "same pass {same_pass}: D's content");
        assert!(e1.pending().is_empty(), "{:?}", e1.pending());
    }
}

/// Store rows grown, by family.
type Rows = Vec<(String, i64)>;

/// What peer 1 stores for `n` writes on W, outside its node closure (it holds X, not
/// the strong to W) while X's unit carries them at their source: (rows after the writes and
/// the pass end with W's minting commit held, rows after `n` writes awaiting W's record and their
/// carriers gone), each less the rows before.
fn outside_rows(n: usize) -> (Rows, Rows) {
    let reg = crate::common::ak("t:reg.0");
    let (mut lp, x) = base();
    let e0 = &mut lp.peers[0].engine;
    let rec = e0.thing_record(x, None);
    let mut m = Mutation::new();
    let w = m.create(rec);
    strong_m(&mut m, x, w);
    let mc = e0.commit(m).unwrap().unwrap();
    let mut ds = Vec::new();
    for i in 0..n {
        lp.peers[0].clock.advance(1);
        let mut m = Mutation::new();
        m.set(w, &reg, &Value::Int(i as i64)).unwrap();
        ds.push(lp.peers[0].engine.commit(m).unwrap().unwrap());
    }
    let diff = |a: &std::collections::BTreeMap<String, (usize, usize)>, b: &std::collections::BTreeMap<String, (usize, usize)>| -> Rows {
        a.keys().chain(b.keys()).collect::<BTreeSet<_>>().into_iter().map(|k| (k.clone(), b.get(k).map_or(0, |v| v.0) as i64 - a.get(k).map_or(0, |v| v.0) as i64)).filter(|x| x.1 != 0).collect()
    };
    // minted here: the writes wait, then go at the pass end
    upkeep(&mut lp.peers[1].engine);
    let mut a = lp.copy().unwrap();
    let before = a.peers[1].engine.census().unwrap();
    give_parts(&mut a, &mc, |t| t != x);
    // whole, as X's unit carries them at their source
    for d in &ds {
        let pk = a.peers[0].engine.package(d).unwrap().unwrap();
        a.deliver_any(1, &pk).unwrap();
    }
    upkeep(&mut a.peers[1].engine);
    let minted = diff(&before, &a.peers[1].engine.census().unwrap());
    // not minted here: they wait while carried; their carriers go
    let mut b = lp.copy().unwrap();
    let before = b.peers[1].engine.census().unwrap();
    // whole, as X's unit carries them at their source
    for d in &ds {
        let pk = b.peers[0].engine.package(d).unwrap().unwrap();
        b.deliver_any(1, &pk).unwrap();
    }
    upkeep(&mut b.peers[1].engine);
    assert_eq!(b.peers[1].engine.pending().len(), n, "they wait while carried");
    for d in &ds {
        b.peers[1].engine.release_entry(d).unwrap();
    }
    upkeep(&mut b.peers[1].engine);
    let carried = diff(&before, &b.peers[1].engine.census().unwrap());
    (minted, carried)
}

// spec/commits.md §4 Pending storage, Outside the node closure, notes/test-scale.md Scale: writes
// on a thing outside the node closure leave nothing once not carried (minting commit held) or once
// their carriers go, the same rows at n and 10n.
#[test]
fn writes_outside_the_node_closure_store_nothing_once_not_carried() {
    let (s, l) = (outside_rows(3), outside_rows(30));
    assert_eq!(s, l, "the same rows at n and 10n");
    // a row may go (an ask, `mw/`, of a commit whose part not received arrived), none comes
    assert!(s.1.iter().all(|(_, d)| *d < 0), "nothing left once their carriers go: {:?}", s.1);
}

/// `base` with W: peer 0's thing (the test retention setting), peer 1 granted read on it but not
/// holding it, so W stays outside peer 1's node closure; in the same sync pass (its record
/// judged at the pass end) peer 1 holds W's record and secrets. Then commit `c` by peer 0 writes
/// W (`t:reg.0` the secret, `t:list.0`) and, if `aside`, X (`t:tags.0`), every part expiring an
/// hour on if `expiring` (at the time returned): at peer 1 W's parts wait, aside under `c`
/// applied for its X part, else with `c` pending whole.
fn waiting_on_w(expiring: bool, aside: bool) -> (LocalPeer, Tid, Tid, CommitId, u64) {
    let ((mut lp, x), ps) = base_n(2);
    let e0 = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let w = e0.new_thing(&mut m, ps[0]);
    m.set(w, &ct::RETENTION, &crate::common::test_setting()).unwrap();
    e0.commit(m).unwrap();
    e0.grant(&w, &ps[1], &crate::flows::grant_of(osis_base::Role::Read)).unwrap();
    for c in lp.peers[0].engine.commit_ids() {
        give(&mut lp, &c);
    }
    lp.peers[0].clock.advance(5);
    let (tags, reg, list) = (crate::common::ak("t:tags.0"), crate::common::ak("t:reg.0"), crate::common::ak("t:list.0"));
    let mut m = Mutation::new();
    m.set(w, &reg, &Value::Str("SECRET-W8a3".into())).unwrap();
    m.set(w, &list, &Value::List(vec![Value::Str("a".into())])).unwrap();
    let mut parts = vec![(w, &reg), (w, &list)];
    if aside {
        m.set(x, &tags, &Value::Set([Value::Str("x".into())].into_iter().collect())).unwrap();
        parts.push((x, &tags));
    }
    let exp = lp.peers[0].engine.wall().0 + 3_600_000;
    if expiring {
        // one expiry per commit (spec/history.md §9)
        for (t, k) in parts {
            m.expires(t, k, osis_base::Time(exp)).unwrap();
        }
    }
    let c = lp.peers[0].engine.commit(m).unwrap().unwrap();
    give(&mut lp, &c);
    let e1 = &mut lp.peers[1].engine;
    assert!(!e1.closure_holds(&w), "W outside");
    assert!(e1.core.created(&w).is_some(), "W's record held");
    assert_eq!(e1.commit_ids().contains(&c), aside, "applied for its X part");
    assert!(e1.pending().iter().any(|(p, r)| *p == c && *r == osis_engine::Reason::Outside(w)), "W's parts wait: {:?}", e1.pending());
    (lp, x, w, c, exp)
}

/// Peer 1 holds W from its node thing: W enters its node closure, what it pulls anew given.
fn enter(lp: &mut LocalPeer, w: Tid) {
    let d1 = lp.peers[1].engine.tid();
    let mut m = Mutation::new();
    strong_m(&mut m, d1, w);
    lp.peers[1].engine.commit(m).unwrap();
    assert!(lp.peers[1].engine.closure_holds(&w));
    pull(lp);
    upkeep(&mut lp.peers[1].engine);
}

// spec/commits.md §4 (Judged again: the thing a part waits on entering the node closure),
// spec/history.md §8 Waiting parts: commit `c` pends whole on W (`waiting_on_w`) when peer 0's
// request purging both its parts comes. A part both purged and waiting still waits: once W
// enters, with nothing sent again, `c` is examined and applies, its parts gone, as a node
// reopened then reads it.
#[test]
fn a_purged_part_waiting_outside_joins_once_its_thing_enters() {
    let (reg, list) = (crate::common::ak("t:reg.0"), crate::common::ak("t:list.0"));
    let (mut lp, x, w, c, _) = waiting_on_w(false, false);
    let mut m = Mutation::new();
    m.set(x, &reg, &Value::Str("x".into())).unwrap();
    m.purge_commit(c, w, reg.clone());
    m.purge_commit(c, w, list.clone());
    let p = lp.peers[0].engine.commit(m).unwrap().unwrap();
    let pk = lp.peers[0].engine.package(&p).unwrap().unwrap();
    assert_eq!(lp.deliver(1, &pk).unwrap(), osis_engine::Ingested::Applied(p));
    let d1 = lp.peers[1].engine.tid();
    let mut m = Mutation::new();
    strong_m(&mut m, d1, w);
    lp.peers[1].engine.commit(m).unwrap();
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.closure_holds(&w));
    assert!(e1.pending().is_empty() && e1.commit_ids().contains(&c), "c examined once W entered: {:?}", e1.pending());
    let live = (e1.get(&w, &reg).unwrap(), e1.get(&w, &list).unwrap());
    assert_eq!(live, (None, None), "both gone");
    e1.reload().unwrap();
    assert_eq!((e1.get(&w, &reg).unwrap(), e1.get(&w, &list).unwrap()), live, "as reopened");
}

// spec/sync-set.md §4, spec/history.md §12 What a held thing needs: a locator's target and the
// chain it was found with are kept, and the target wanted, until the locator is let go. Peer 1 redeems a locator of D (minted with X),
// found within X. X's record arrives and a pass ends: X stays, as does the target, though nothing
// held needs either, and D is still wanted; the locator let go and what was found of D with it,
// both go at the next pass end.
// Failed with X dropped at the first pass end (nothing rooted a locator's target or its found
// chain), and with D wanted only while its record is not held.
#[test]
fn a_locators_found_chain_stays_while_it_is_redeemed() {
    let (mut lp, ps) = crate::flows::accounts(2);
    let e0 = &mut lp.peers[0].engine;
    let mut m = Mutation::new();
    let x = e0.new_actor_in(&mut m, ps[0]);
    e0.commit(m).unwrap();
    let d = lp.peers[0].engine.new_actor(x).unwrap();
    let e1 = &mut lp.peers[1].engine;
    e1.follow_locator(&osis_blob::Locator { target: d, peers: Vec::new(), point: None }).unwrap();
    e1.set_found(d, Some(vec![x])).unwrap();
    for c in lp.peers[0].engine.commit_ids() {
        give(&mut lp, &c);
    }
    upkeep(&mut lp.peers[1].engine);
    assert!(lp.peers[1].engine.core.created(&x).is_some(), "the found chain stays");
    assert!(lp.peers[1].engine.core.created(&d).is_some(), "the target stays");
    assert!(lp.peers[1].engine.wants(&d), "and is wanted, its record held");
    lp.peers[1].engine.unfollow_locator(&d);
    // D wanted no more, sync lets what a peer found of it go (spec/sync-opens.md §4 Wanted)
    assert!(!lp.peers[1].engine.wants(&d));
    lp.peers[1].engine.set_found(d, None).unwrap();
    upkeep(&mut lp.peers[1].engine);
    assert!(lp.peers[1].engine.core.created(&x).is_none() && lp.peers[1].engine.core.created(&d).is_none(), "both go once the locator is let go");
}

// spec/commits.md §4 Pending, notes/pending.md (The rule): at quiet a node pends only on a local
// input not in hand, and only while carried (`Engine::pends_at_quiet`, the quiet check of the
// osis world and the osis-sync harness). Content waiting on a thing outside the node closure,
// whole or aside, may stand; a write waiting for its author's grant, which sources serve, may
// not. Fails if the check reads an outside wait as one sources serve, or the other way round.
#[test]
fn at_quiet_an_outside_wait_stands_and_a_wait_on_sources_does_not() {
    for aside in [false, true] {
        let (mut lp, _, _, _, _) = waiting_on_w(false, aside);
        assert_eq!(lp.peers[1].engine.pends_at_quiet(|_, _| false).unwrap(), vec![], "aside {aside}");
    }
    let ((mut lp, x), ps) = base_n(3);
    lp.peers[0].engine.grant(&x, &ps[2], &crate::flows::grant_of(osis_base::Role::Write)).unwrap();
    lp.hold_at(2, x);
    lp.sync(0, 2).unwrap();
    let mut m = Mutation::new();
    m.set(x, &crate::common::ak("t:reg.0"), &Value::Str("x".into())).unwrap();
    let c = lp.peers[2].engine.commit(m).unwrap().unwrap();
    let pk = lp.peers[2].engine.package(&c).unwrap().unwrap();
    lp.deliver_any(1, &pk).unwrap();
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.pending().iter().any(|(p, r)| *p == c && matches!(r, osis_engine::Reason::MissingChain(_))), "{:?}", e1.pending());
    assert_eq!(e1.pends_at_quiet(|_, _| false).unwrap().into_iter().map(|(p, _)| p).collect::<Vec<_>>(), vec![c]);
}

// spec/commits.md §4 Pending storage, Outside the node closure: carriers are per part. Commit
// `c` applied for its part on X, its parts on W waiting aside (`waiting_on_w`), W's minting held:
// no unit peer 1 syncs carries them, so once the pass they came in ends they count as never
// received while `c` keeps its carrier; W entering brings them back. Fails with carriers read
// per commit: the parts stay while the commit's entry does.
#[test]
fn a_part_no_unit_carries_goes_while_its_commit_is_carried() {
    let (mut lp, _, w, c, _) = waiting_on_w(false, true);
    let e1 = &mut lp.peers[1].engine;
    assert!(e1.core.ix.carriers.contains_key(&c), "control: c carried");
    e1.settle_needs().unwrap();
    assert!(!e1.pends(&c), "W's parts gone: {:?}", e1.pending());
    assert!(e1.core.ix.carriers.contains_key(&c), "c still carried");
    enter(&mut lp, w);
    assert_eq!(lp.peers[1].engine.get(&w, &crate::common::ak("t:reg.0")).unwrap(), Some(Value::Str("SECRET-W8a3".into())), "brought again as W entered");
}
