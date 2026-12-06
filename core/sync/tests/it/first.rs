//! A first sync of many units (spec/sync-streams.md §4 Costs, Joining; spec/sync.md §2): node 0
//! makes a root with `n` independent members (each minted with the root as admin, then made
//! independent), node 1's account keeps the root unread; node 2's account is granted read on the root and
//! syncs the closure for the first time. Counted at n and 5n members, never timed.

use crate::harness::Step::*;
use crate::harness::history::{Gives, world_of};
use crate::harness::{Fetches, World, fixture, fixture_with, play};
use osis_base::BlobId;
use osis_engine::sync::Holding;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

const N: usize = 1;
/// The larger size: growth shows at any size past n, and each member adds to the run.
const LARGE: usize = 5 * N;

/// Node 0 has made thing 0 (the root) and `n` members minted with it as admin, each independent, node 1 keeps
/// the root unread, quiet (built on the world of `N` members).
fn closure(n: usize) -> World {
    fixture(&format!("first closure {n}"), || {
        let mut w = if n == N { world_of(0, 3, 3) } else { closure(N) };
        let mut steps = Vec::new();
        if n == N {
            steps.extend([New(0), Rotate(0, 0), Grant(0, 0, 1, Gives::Syncs)]);
        }
        for k in w.history.things.len().max(1)..=n {
            steps.extend([NewIn(0, 0), Rotate(0, k)]);
        }
        steps.extend([Run, Cut(0, 1), Run]);
        let _ = play(&mut w, &steps, String::new());
        w
    })
}

/// Counts exact from here (`idle::exact`).
fn exact() {
    osis_base::memo::check_effects(false);
    osis_base::costs::take();
}

/// What node 2's first sync of the closure costs: deliveries, the frames each node sent each other
/// node per kind (count, bytes), each blob fetched per node pair (how the fetcher held the unit
/// it asked it under, once per fetch: `Net::fetched`), and the named counters.
#[derive(Clone)]
struct Cost {
    deliveries: u64,
    frames: BTreeMap<(usize, usize, &'static str), (u64, u64)>,
    fetched: BTreeMap<(usize, usize), Fetches>,
    /// Blobs a node fetched and holds no entry of at the end (under any unit), per fetcher.
    unkept: BTreeMap<usize, Vec<BlobId>>,
    /// Per fetcher and blob it fetched and keeps, how many units it holds an entry of it under.
    carriers: BTreeMap<(usize, BlobId), usize>,
    /// Blobs fetched that the minting node (node 0) holds no entry of at the end: its record blob
    /// that the grant made lose, which a reader fetches or not as timing has it.
    lost: BTreeSet<BlobId>,
    /// Per node, the units it holds entries of, and those of them with no head logged.
    heads: Vec<(usize, Vec<osis_engine::sync::Unit>)>,
    costs: Vec<(&'static str, u64)>,
}

impl Cost {
    /// Frames of `kind` node `a` sent node `b`: (count, bytes).
    fn sent(&self, a: usize, b: usize, kind: &str) -> (u64, u64) {
        self.frames.iter().find(|((x, y, k), _)| (*x, *y, *k) == (a, b, kind)).map_or((0, 0), |(_, v)| *v)
    }
}

/// Node 2's account granted read on the root, then run to quiet: what it cost (`Cost`).
fn first(w: &mut World) -> Cost {
    exact();
    let (d, frames) = (w.deliveries, w.net.frames.clone());
    w.net.count_fetched = true;
    w.net.fetched.clear();
    let _ = play(w, &[Grant(0, 0, 2, Gives::Reads), Run], String::new());
    let mut out = w.net.frames.clone();
    for (k, (n, b)) in frames {
        let e = out.get_mut(&k).unwrap();
        e.0 -= n;
        e.1 -= b;
    }
    out.retain(|_, v| v.0 > 0);
    let costs = osis_base::costs::take().into_iter().map(|(k, _, n)| (k, n)).collect();
    let mut unkept: BTreeMap<usize, Vec<BlobId>> = BTreeMap::new();
    let mut lost = BTreeSet::new();
    let mut carriers = BTreeMap::new();
    for ((_, to), blobs) in &w.net.fetched {
        for b in blobs.keys() {
            let units = w.store(*to).naming(b).unwrap().len();
            if units == 0 {
                unkept.entry(*to).or_default().push(*b);
            } else {
                carriers.insert((*to, *b), units);
            }
            if w.store(0).naming(b).unwrap().is_empty() {
                lost.insert(*b);
            }
        }
    }
    let heads = (0..3)
        .map(|i| {
            let store = w.store(i).clone();
            let held: Vec<_> = store.syncs().into_keys().filter(|s| !store.entries(s).unwrap().is_empty()).collect();
            (held.len(), held.into_iter().filter(|s| store.head(s).unwrap().is_none()).collect())
        })
        .collect();
    Cost { deliveries: w.deliveries - d, frames: out, fetched: w.net.fetched.clone(), unkept, carriers, lost, heads, costs }
}

/// `first` over the closure of `n` members, once per process (a world is a function of its seed).
fn cost(n: usize) -> Cost {
    // held while it runs: the tests asking for the same size wait for it, not run it again
    static COSTS: Mutex<BTreeMap<usize, Cost>> = Mutex::new(BTreeMap::new());
    let mut costs = COSTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    costs.entry(n).or_insert_with(|| first(&mut closure(n))).clone()
}

// spec/sync-judgement.md §3 (Own store: an entry of the body under S it pulled stands as that
// log, another's body or certificate logged only once S's first sync here ended or a complete
// pass of S did), spec/permissions.md §4 (Logging certificates: except what an entry under the
// unit already holds): a new reader syncing a closure from the node that minted it logs no copy
// of what that node holds under each member's unit, so what the minting node fetches back from
// the reader does not grow with the members: as many fetches and blobs at 5n members as at n.
// (Bytes are not compared: which record blobs it fetches and drops, and their sizes, follow the
// run's order.)
#[ignore = "step 3 piece 4 (notes/dependence-proposal.md Build order): untraced since randomize went (first.rs:124, the minting node fetched from the reader 1 times at n, 2 at 5n)"]
#[test]
fn a_new_reader_logs_no_copy_of_what_its_source_holds_spec_sync_judgement_3() {
    let (small, large) = (cost(N), cost(LARGE));
    let (asked, answered) = ((small.sent(0, 2, "Fetch"), large.sent(0, 2, "Fetch")), (small.fetched.get(&(2, 0)).map_or(0, |m| m.len()), large.fetched.get(&(2, 0)).map_or(0, |m| m.len())));
    assert!(asked.1.0 <= asked.0.0, "the minting node fetched from the reader {} times at n, {} at 5n", asked.0.0, asked.1.0);
    assert!(answered.1 <= answered.0, "the reader sent the minting node {} blobs at n, {} at 5n", answered.0, answered.1);
}

// spec/sync-streams.md §4 (Joining: opens from one Offer batch join in one Pull; Bodies: a
// requester fetches every body announced without bytes), spec/wire.md §11.2 (Fetch: blob IDs
// grouped by unit): the members' opens go in one Offer, their joins in one Pull, their bodies
// in Fetches of up to `MAX_FETCH_IDS` whatever units they are under, so a first sync's round
// trips do not grow per member: 159 deliveries at 2 members, 157 at 5 and 10, 161 at 20
// (`probe_first`). Counted from 2 members: with one, no blob is carried under two members' units, so
// none waits on its fetch under another (Bodies: not asked while asked under another unit),
// and the first sync takes two Fetch round trips fewer (133 deliveries).
#[test]
#[ignore = "step 3 piece 2 (notes/dependence-proposal.md Build order): 122 deliveries at 2 members, 178 at 5 (first.rs:140; the spec's Joining gives one Offer and one Pull for the members): per member about 6 Heads (Error answers: asked of peers not holding the unit), 27 Units frames, 4 Wants and a Found, 2.7 Pulls, as each member's unit comes to be held one at a time (wanted, found, then read)"]
fn a_first_sync_of_n_units_takes_the_same_round_trips_spec_sync_streams_4() {
    const MEMBERS: u64 = (LARGE - 2) as u64;
    let (small, large) = (cost(2), cost(LARGE));
    assert!(large.deliveries <= small.deliveries + 2 * MEMBERS, "{} deliveries at 2 members, {} at {LARGE}", small.deliveries, large.deliveries);
    let (a, b) = (small.sent(2, 0, "Fetch").0, large.sent(2, 0, "Fetch").0);
    assert!(b <= a + 1, "the reader sent {a} Fetches at 2 members, {b} at {LARGE}");
}

/// The blobs fetched more than once under one holding (`Cost::fetched`), with how each fetch held.
fn again(fetches: &Fetches) -> Vec<(&BlobId, &Vec<Option<Holding>>)> {
    fetches.iter().filter(|(_, hs)| hs.iter().collect::<BTreeSet<_>>().len() < hs.len()).collect()
}

// spec/sync-streams.md §4 (Bodies: only blob IDs its store lacks are fetched; an entry whose
// blob's bytes it holds under another unit is taken with them; a blob counts as asked while a
// fetch of it from some source is unanswered): a blob a node keeps, carried under several units
// (a certificate copy of the root's roles under every member's), is fetched once per holding,
// whatever the number of units announcing it. Once per holding, as spec/sync-judgement.md §6
// (Read and unread move: a stub raised to read pulls S anew) has it: the reader follows its grant
// signal as the root's stub first, and what the stub's sources showed goes with that member, so
// a record blob it fetched and dropped as a stub it may fetch again as a reader. A blob the node
// drops is fetched again where another unit announces it after the drop (its store lacks it; a
// copy counts only while held, spec/permissions.md §4): what the minting node fetches back and
// drops is the next tests' and `a_new_reader_logs_no_copy_of_what_its_source_holds_*`.
#[test]
fn a_blob_is_fetched_once_per_holding_whatever_units_carry_it_spec_sync_streams_4() {
    let large = cost(LARGE);
    for ((a, b), blobs) in &large.fetched {
        let again: Vec<_> = again(blobs).into_iter().filter(|(x, _)| large.carriers.contains_key(&(*b, **x))).collect();
        assert!(again.is_empty(), "node {b} fetched from node {a} again under one holding: {again:?}");
    }
    assert!(large.carriers.values().any(|n| *n > 1), "no blob kept is carried under two units: the case is not reached");
}

// spec/permissions.md §4 (Logging certificates: a record or list blob counts once opened, while
// held here or at a source, and one losing to another leaves the own store), spec/sync-streams.md §4
// (Bodies: nor one it counts is fetched): what a new reader fetches and does not keep is only
// what it could judge by opening it alone (the minting node's record blob that the grant made lose,
// which the store keeping the root unread still lists until that node's Delete reaches it, left
// out of the count: `Cost::lost`), once per holding of the unit it is under
// (spec/sync-judgement.md §6 Read and unread move: a raise pulls S anew) and as many at 5n members
// as at n.
#[test]
fn what_a_reader_fetches_and_drops_does_not_grow_spec_permissions_4() {
    let (small, large) = (cost(N), cost(LARGE));
    let count = |c: &Cost| c.unkept.values().flatten().filter(|b| !c.lost.contains(b)).count();
    assert!(count(&large) <= count(&small), "fetched and not kept: {:?} at n, {:?} at 5n", small.unkept, large.unkept);
    for (to, blobs) in &large.unkept {
        let fetches: Fetches = blobs.iter().map(|b| (*b, large.fetched.iter().filter(|((_, t), _)| t == to).filter_map(|(_, m)| m.get(b)).flatten().copied().collect())).collect();
        let again = again(&fetches);
        assert!(again.is_empty(), "node {to} fetched what it does not keep again under one holding: {again:?}");
    }
}

// spec/sync-streams.md §4 (Reading: a server reads its log after its served heads are logged;
// Pushes: ephemeral entries go only in a message with a cursor): a node holding an entry of S has
// S's head logged, so its log names a position whenever it serves S and no ephemeral entry is
// held back for one (streams::ephemeral_entries_wait_for_a_log_position builds that case on a
// bare store): the minting node, the node keeping the closure unread and the new reader alike.
#[test]
fn a_node_holding_an_entry_of_s_has_its_head_logged_spec_sync_streams_4() {
    let c = cost(N);
    for (i, (held, missing)) in c.heads.iter().enumerate() {
        assert!(*held > 0, "node {i} holds entries");
        assert!(missing.is_empty(), "node {i} holds entries of {missing:?} with no head logged");
    }
}

/// `world_of(0, 2, 3)` where node 2 has made thing t and node 0 is cut off from node 2; built once
/// per process (`fixture_with`).
fn cut_off() -> (World, osis_base::Tid) {
    fixture_with("first cut off", || {
        let mut w = world_of(0, 2, 3);
        let _ = play(&mut w, &[New(2), Run, Partition(0, 2)], String::new());
        let t = w.history.things[0].0;
        (w, t)
    })
}

/// Node 0 grants node 1's account sync on t (a new kept unit S at the store, node 1), stepped until
/// node 0 shares S with node 1 (held by spec/sync-set.md §2 Kept units at readers), then cut off
/// from it too, before its first sync of S ends: its log of node 2's bodies under S waits for a
/// complete pass, which waits for node 1, recorded holding S. S.
fn named_then_cut(w: &mut World, t: osis_base::Tid) -> osis_engine::sync::Unit {
    let _ = play(w, &[Grant(0, 0, 1, Gives::Syncs)], String::new());
    let s = osis_engine::sync::Unit::kept(t);
    let mut steps = 0;
    while !w.node(0).node.status_of(&s).is_some_and(|x| !x.sources.is_empty()) {
        assert!(w.step_or_wake(), "node 0 comes to hold S");
        steps += 1;
        assert!(steps < 100_000);
    }
    w.partition(0, 1);
    s
}

/// Whether node 2's bodies are must-hold under S at node 0, and node 0 logs each.
fn must_hold_logged(w: &mut World, s: &osis_engine::sync::Unit) -> bool {
    let must: Vec<_> = w.engine(0).commit_ids().into_iter().filter(|c| w.node(0).node.read().verdict(s, c) == Some(osis_sync::read::Verdict::Must)).collect();
    !must.is_empty() && must.iter().all(|c| w.engine(0).commit_blobs(c).unwrap().iter().any(|b| w.store(0).entry(s, b).unwrap().is_some()))
}

// spec/sync-judgement.md §3 (Own store: another's body logged only once S's first sync here ended
// or a complete pass of S did), spec/sync-status.md §1 (PASS_WAIT_MS: a complete pass waits for a
// recorded peer holding S): node 0 grants node 1's account sync on node 2's thing (a new kept unit
// S) and is cut off from node 1 once it named S (`named_then_cut`). Its log of node 2's bodies
// under S waits for the pass, still under way when a run's horizon, shorter than
// `PASS_WAIT_MS`, is reached (as at a pass begun late in a run, after a failed step restarted the
// node); quiet waits it out, so every must-hold body is logged (`World::run`'s quiet check).
#[test]
fn a_log_waits_out_its_pass_spec_sync_judgement_3() {
    let (mut w, t) = cut_off();
    let s = named_then_cut(&mut w, t);
    w.horizon_ms = osis_proto::limits::PASS_WAIT_MS / 2;
    w.run();
    assert!(w.node(0).node.status_of(&s).is_some_and(|x| x.pass_waits.is_none()), "the pass ended");
    assert!(must_hold_logged(&mut w, &s), "node 2's bodies logged");
}

// spec/sync-status.md §1 (PASS_WAIT_MS: a pass's start is dated durably), spec/sync-streams.md §1
// (Waits: a pass's start outlives a restart): as `a_log_waits_out_its_pass`, node 0 restarting
// every quarter of `PASS_WAIT_MS`; the pass ends `PASS_WAIT_MS` after it first began all the same,
// and the bodies are logged. Fails with a pass's wait counted from each start.
#[test]
fn restarts_hold_no_pass_past_its_wait_spec_sync_status_1() {
    use osis_proto::limits::PASS_WAIT_MS;
    let (mut w, t) = cut_off();
    let s = named_then_cut(&mut w, t);
    for _ in 0..3 {
        w.advance(PASS_WAIT_MS / 4);
        assert!(w.node(0).node.status_of(&s).is_some_and(|x| x.pass_waits.is_some()), "under way");
        assert!(!must_hold_logged(&mut w, &s), "node 2's bodies wait for the pass");
        w.power_off(0);
        w.power_on(0);
    }
    w.advance(PASS_WAIT_MS / 4 + 60_000);
    assert!(w.node(0).node.status_of(&s).is_some_and(|x| x.pass_waits.is_none()), "the pass ended");
    assert!(must_hold_logged(&mut w, &s), "node 2's bodies logged");
}

/// By hand: every counter and the frame census of the first sync at n and 10n members
/// (`--ignored --nocapture`). What issues/many-units-cost.md counts.
#[test]
#[ignore = "by hand: prints counts"]
fn probe_first() {
    for n in [N, LARGE, 10 * N] {
        let mut w = closure(n);
        let c = first(&mut w);
        println!("F{n} deliveries {}", c.deliveries);
        println!("F{n} unkept {:?}", c.unkept);
        println!("F{n} fetched twice {:?}", c.fetched.iter().map(|(k, v)| (k, v.values().filter(|x| x.len() > 1).count())).collect::<Vec<_>>());
        for ((a, b, k), (count, bytes)) in &c.frames {
            println!("  F{n} {a}->{b} {k} {count} {bytes}");
        }
        for (k, v) in &c.costs {
            println!("  F{n} {k} {v}");
        }
    }
}

