//! Every thing has an address (held_model::addresses; notes/carriage-design.md): the carriage
//! cases an address per thing answers as hand worlds, and
//! random histories against the oracle, each control failing.
use held_model::addresses::*;

/// Nodes 0..n, each with an account it administers and strongly references from its root.
fn net(n: usize) -> (Net, Vec<T>) {
    let mut net = Net { parent: vec![None], ..Net::default() };
    let mut accounts = vec![];
    for i in 0..n {
        net.node();
        let a = net.mint(None);
        let (thing, root) = (net.nodes[i].thing, net.nodes[i].root);
        net.nodes[i].records.insert(a);
        net.write(i, a, Op::Grant(thing, Some(Role::Admin)));
        net.write(i, root, Op::Strong(a, true));
        accounts.push(a);
    }
    (net, accounts)
}

fn values(net: &Net, n: usize, x: T) -> usize {
    net.nodes[n].has.iter().filter(|&&c| net.commits[c].on == x && net.commits[c].op == Op::Value).count()
}

/// Split units: D is minted with T1 (node 0's), T2 (node 1's) holds read on T1, and
/// node 2, reading both, writes T2's strong to D, then stops holding either. Each of nodes 0 and
/// 1 writes D: each gets the other's write with no node reading both T1 and T2 left.
fn split_units(rule: Rule) -> (Net, T) {
    let (mut net, a) = net(3);
    net.rule = Some(rule);
    let t1 = net.make(0, None, a[0]);
    let t2 = net.make(1, None, a[1]);
    net.write(0, t1, Op::Grant(a[0], Some(Role::Admin)));
    net.write(1, t2, Op::Grant(a[1], Some(Role::Admin)));
    net.write(0, t1, Op::Grant(t2, Some(Role::Read)));
    let g = net.write(0, t1, Op::Grant(a[2], Some(Role::Read)));
    net.tell(2, g);
    let g = net.write(1, t2, Op::Grant(a[2], Some(Role::Read)));
    net.tell(2, g);
    let root2 = net.nodes[2].root;
    net.nodes[2].records.extend([t1, t2]);
    net.write(2, root2, Op::Strong(t1, true));
    net.write(2, root2, Op::Strong(t2, true));
    let d = net.make(0, Some(t1), t1);
    net.settle();
    net.write(2, t2, Op::Strong(d, true));
    net.settle();
    net.write(2, root2, Op::Strong(t1, false));
    net.write(2, root2, Op::Strong(t2, false));
    net.settle();
    net.write(0, d, Op::Value);
    net.write(1, d, Op::Value);
    net.settle();
    (net, d)
}

#[test]
fn addresses_split_units_share_the_thing() {
    let (net, d) = split_units(Rule::SPEC);
    assert_eq!(net.check(), Vec::<String>::new());
    for n in 0..2 {
        assert!(net.view_of(n).read.contains(&d), "node {n} reads D");
        assert_eq!(values(&net, n, d), 2, "node {n} holds both writes");
    }
    assert!(!net.view_of(2).holds(d));
}

/// Split units without reached things' stubs: node 1 never finds D.
#[test]
fn addresses_split_units_need_reached_stubs() {
    let (net, d) = split_units(Rule { reached_stubs: false, ..Rule::SPEC });
    assert!(!net.view_of(1).read.contains(&d));
}

/// Node roots: nodes 0 and 1 of one account hold D, minted with I (which the account reads), from
/// their own roots alone. Each gets the other's write.
#[test]
fn addresses_node_roots_share_the_thing() {
    let (mut net, a) = net(3);
    let (t1, root0, root1) = (net.nodes[1].thing, net.nodes[0].root, net.nodes[1].root);
    let g = net.write(0, a[0], Op::Grant(t1, Some(Role::Admin)));
    net.tell(1, g);
    net.nodes[1].records.insert(a[0]);
    net.write(1, root1, Op::Strong(a[0], true));
    let i = net.make(2, None, a[2]);
    net.write(2, i, Op::Grant(a[2], Some(Role::Admin)));
    let g = net.write(2, i, Op::Grant(a[0], Some(Role::Read)));
    net.tell(0, g);
    net.settle();
    let d = net.make(0, Some(i), root0);
    net.write(1, root1, Op::Strong(d, true));
    net.write(0, d, Op::Value);
    net.settle();
    net.write(1, d, Op::Value);
    net.settle();
    assert_eq!(net.check(), Vec::<String>::new());
    for n in 0..2 {
        assert_eq!(values(&net, n, d), 2, "node {n} holds both writes");
    }
}

/// The public's read through a holder: P is public, D minted with P; a stranger (node 1) redeems a
/// locator to D naming P and reads it, and still reads it once D is a sharing point (a grant on
/// it to node 0's account): the public reads D through P's record grant. Without the public's
/// role through holders the stranger never reads D.
#[test]
fn addresses_a_stranger_reads_a_public_things_child_through_its_record_grant() {
    for through in [true, false] {
        let (mut net, a) = net(2);
        net.rule = Some(Rule { public_through_holders: through, ..Rule::SPEC });
        let p = net.make(0, None, a[0]);
        net.write(0, p, Op::Grant(a[0], Some(Role::Admin)));
        net.write(0, p, Op::Grant(PUBLIC, Some(Role::Read)));
        let d = net.make(0, Some(p), p);
        net.write(0, d, Op::Value);
        net.nodes[1].locators.insert((p, d));
        let root1 = net.nodes[1].root;
        net.write(1, root1, Op::Strong(d, true));
        net.settle();
        net.write(0, d, Op::Grant(a[0], Some(Role::Write)));
        net.write(0, d, Op::Value);
        net.settle();
        assert_eq!(net.check(), Vec::<String>::new());
        assert_eq!(values(&net, 1, d), if through { 2 } else { 0 }, "through holders: {through}");
    }
}

/// A sync-only referrer: G (node 1's) holds sync on I and strongly references D, minted with I.
/// Node 1 keeps D unread, its kept unit filled by node 0, which reads D, and reads none of it.
#[test]
fn addresses_a_sync_only_referrer_keeps_the_thing_unread() {
    let (mut net, a) = net(2);
    let i = net.make(0, None, a[0]);
    net.write(0, i, Op::Grant(a[0], Some(Role::Admin)));
    let d = net.make(0, Some(i), i);
    let g = net.make(1, None, a[1]);
    net.write(1, g, Op::Grant(a[1], Some(Role::Admin)));
    let c = net.write(0, i, Op::Grant(g, Some(Role::Sync)));
    net.tell(1, c);
    net.nodes[1].locators.insert((i, d));
    net.write(1, g, Op::Strong(d, true));
    net.write(0, d, Op::Value);
    net.settle();
    assert_eq!(net.check(), Vec::<String>::new());
    assert!(net.view_of(1).kept.contains(&d));
    let bag = &net.nodes[1].kept[&d];
    assert!(bag.iter().any(|&c| net.commits[c].op == Op::Value), "D's value kept unread");
    assert_eq!(values(&net, 1, d), 0);
}

/// A grant on D one reader has not seen: nodes 0 and 1 of one account read D, minted with the
/// account; node 0 grants node 2's account read on D (D becomes a sharing point at node 0 alone)
/// and writes D, then removes the grant (a sharing point no more at node 0) and writes again.
/// Node 1 gets every write: the account covers D at both whatever each has seen.
#[test]
fn addresses_a_grant_one_reader_missed_still_shares() {
    let (mut net, a) = net(3);
    let (t1, root1) = (net.nodes[1].thing, net.nodes[1].root);
    let g = net.write(0, a[0], Op::Grant(t1, Some(Role::Admin)));
    net.tell(1, g);
    net.write(1, root1, Op::Strong(a[0], true));
    let d = net.make(0, Some(a[0]), a[0]);
    net.settle();
    net.write(0, d, Op::Grant(a[2], Some(Role::Read)));
    net.write(0, d, Op::Value);
    net.exchange(0, 1);
    net.write(0, d, Op::Grant(a[2], None));
    net.write(0, d, Op::Value);
    net.exchange(0, 1);
    net.settle();
    assert_eq!(net.check(), Vec::<String>::new());
    assert_eq!(values(&net, 1, d), 2);
}

/// A holder's chain nobody is told of: R (node 0's) grants U (node 1's account) read, X (minted
/// with node 0's account) grants R read, and node 1 strongly references X. Node 1 reads X only by
/// learning R's grant to U, which lives on R and which no node reading U holds: node
/// 1 follows R as a stub because X's roster names it, and opens R by U's claim key at R's head.
/// Without holder stubs node 1 never reads X, nor where both sides judge whether an open covers
/// R's thing unit (node 1 learns its role on R only from the role entries that unit brings).
fn holder_chain(rule: Rule) -> (Net, T) {
    let (mut net, a) = net(2);
    net.rule = Some(rule);
    let r = net.make(0, None, a[0]);
    net.write(0, r, Op::Grant(a[0], Some(Role::Admin)));
    net.write(0, r, Op::Grant(a[1], Some(Role::Read)));
    let x = net.make(0, Some(a[0]), a[0]);
    net.write(0, x, Op::Grant(r, Some(Role::Read)));
    net.write(0, x, Op::Value);
    let root1 = net.nodes[1].root;
    net.nodes[1].records.insert(x);
    net.write(1, root1, Op::Strong(x, true));
    net.settle();
    (net, x)
}

#[test]
fn addresses_a_holders_grant_is_found_by_its_stub() {
    let (net, x) = holder_chain(Rule::SPEC);
    assert_eq!(net.check(), Vec::<String>::new());
    assert_eq!(values(&net, 1, x), 1, "node 1 reads X through U and R");
    for rule in [Rule { holder_stubs: false, ..Rule::SPEC }, Rule { giver_judges_stubs: false, ..Rule::SPEC }] {
        let (net, x) = holder_chain(rule);
        assert_eq!(values(&net, 1, x), 0, "{rule:?}: X is out of reach");
    }
}

/// A lowering one reader missed: node 0 makes T0 and grants node 1's account read on it (and node
/// 2's where `reader`); node 0 mints T2 with T0 and writes it, then, node 1 away, grants node 2's
/// account read on T2 (where `reader`) and removes T0's record grant: node 0 follows T2 as a stub. Its pass
/// with every connected node ends, node 1 none to wait for (its record gone, say: spec/sync-set.md
/// §3 To be waited for), so its old view judges nothing more; then node 1 meets the
/// stub side, or (`reader`) node 2 alone. Node 1 reads T2 no more only if the side holding the
/// lowering covers T2 for it by the record grant T0 once held.
fn lowering_missed(rule: Rule, reader: bool) -> Net {
    let (mut net, a) = net(3);
    net.rule = Some(rule);
    let t0 = net.make(0, None, a[0]);
    net.write(0, t0, Op::Grant(a[0], Some(Role::Admin)));
    let readers: &[usize] = if reader { &[1, 2] } else { &[1] };
    for &n in readers {
        let g = net.write(0, t0, Op::Grant(a[n], Some(Role::Read)));
        net.tell(n, g);
        let root = net.nodes[n].root;
        net.nodes[n].records.insert(t0);
        net.write(n, root, Op::Strong(t0, true));
    }
    let t2 = net.make(0, Some(t0), t0);
    net.write(0, t2, Op::Value);
    net.settle();
    assert_eq!(values(&net, 1, t2), 1, "node 1 reads T2 through T0");
    if reader {
        let g = net.write(0, t2, Op::Grant(a[2], Some(Role::Read)));
        net.tell(2, g);
    }
    net.write(0, t2, Op::Grant(t0, None));
    if reader {
        net.exchange(0, 2);
        net.prune(2);
    }
    net.prune(0);
    net.exchange(if reader { 2 } else { 0 }, 1);
    net.prune(1);
    net
}

#[test]
fn addresses_a_lowering_one_reader_missed_reaches_it() {
    for reader in [false, true] {
        assert_eq!(lowering_missed(Rule::SPEC, reader).check(), Vec::<String>::new(), "reader {reader}");
        assert!(!lowering_missed(Rule { lowered_stubs: false, ..Rule::SPEC }, reader).check().is_empty(), "reader {reader}: control");
    }
}

/// Random histories, told and untold, agree with the oracle; without wanted things they do not.
#[test]
fn addresses_histories_agree_and_each_control_fails() {
    histories(0..16, &[Rule { wanted: false, ..Rule::SPEC }]);
}

/// `addresses_histories_*` over more seeds (`OSIS_HELD_SEEDS`, default 300), with each control
/// the histories reach; the other controls fail the hand worlds alone (`lowered_stubs`: histories wait for every node
/// after a node's own grant, no record modelled; `holder_stubs`,
/// `giver_judges_stubs`, `public_through_holders`).
#[test]
#[ignore = "by hand: 300 seeds (OSIS_HELD_SEEDS)"]
fn addresses_histories_large() {
    let n: u64 = std::env::var("OSIS_HELD_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    histories(0..n, &[Rule { opens: Opens::KeyMinted, ..Rule::SPEC }, Rule { wanted: false, ..Rule::SPEC }, Rule { reached_stubs: false, ..Rule::SPEC }]);
}

/// Every history of `seeds`, told and untold, under the spec's rule and each control, one per
/// job on every core (`par_map`): the spec's fail none, each control some.
fn histories(seeds: std::ops::Range<u64>, controls: &[Rule]) {
    let rules: Vec<Rule> = [Rule::SPEC].into_iter().chain(controls.iter().copied()).collect();
    let mut jobs: Vec<(usize, bool, u64)> = Vec::new();
    for r in 0..rules.len() {
        for t in [true, false] {
            jobs.extend(seeds.clone().map(|s| (r, t, s)));
        }
    }
    let fails = crate::util::par_map(&jobs, |&(r, tell, s)| history_told(s, 4, 60, rules[r], tell).check());
    let failing = |r: usize| jobs.iter().zip(&fails).filter(move |(j, f)| j.0 == r && !f.is_empty());
    let spec: Vec<_> = failing(0).map(|(j, f)| (j.1, j.2, f)).collect();
    assert!(spec.is_empty(), "tell, seed, failures: {:?}", spec.first());
    for (r, control) in rules.iter().enumerate().skip(1) {
        let f = failing(r).count();
        eprintln!("{control:?}: {f} of {} histories fail", 2 * (seeds.end - seeds.start));
        assert!(f > 0 || std::env::var("OSIS_HELD_SHOW").is_ok(), "{control:?} fails nothing");
    }
}

/// By hand: one history (`OSIS_HELD_SEED`; told unless `OSIS_HELD_UNTOLD=1`) printed with each
/// node's view, the oracle's and the first step count at which the check fails.
#[test]
#[ignore = "by hand: prints one history (OSIS_HELD_SEED)"]
fn addresses_show() {
    let seed: u64 = std::env::var("OSIS_HELD_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let tell = std::env::var("OSIS_HELD_UNTOLD").is_err();
    let net = history_told(seed, 4, 60, Rule::SPEC, tell);
    for n in 0..net.nodes.len() {
        eprintln!("node {n} thing {} root {}\n view {:?}\n oracle {:?}\n has {:?} kept {:?}", net.nodes[n].thing, net.nodes[n].root, net.view_of(n), net.oracle(n), net.nodes[n].has, net.nodes[n].kept);
    }
    eprintln!("parents {:?}", net.parent);
    for (i, c) in net.commits.iter().enumerate() {
        eprintln!("  {i}: {c:?}");
    }
    eprintln!("{:?}", net.check());
    let first = (1..=60).find(|&k| !history_told(seed, 4, k, Rule::SPEC, tell).check().is_empty());
    eprintln!("first failing step count: {first:?}");
}
