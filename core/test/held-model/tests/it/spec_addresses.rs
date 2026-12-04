//! Every thing has an address (held_model::addresses; notes/carriage-design.md): the cases of
//! issues/dependent-carriage.md and issues/public-read-through-holders.md as hand worlds, and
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

/// Case 1, split units: D is minted with T1 (node 0's), T2 (node 1's) holds read on T1, and
/// node 2, reading both, writes T2's strong to D, then stops holding either. Each of nodes 0 and
/// 1 writes D: each gets the other's write with no node reading both units left. Under the spec
/// as written node 1 never finds D: it opens nothing on D's record chain.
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
fn addresses_split_units_share_the_dependent() {
    let (net, d) = split_units(Rule::FIX);
    assert_eq!(net.check(), Vec::<String>::new());
    for n in 0..2 {
        assert!(net.view_of(n).read.contains(&d), "node {n} reads D");
        assert_eq!(values(&net, n, d), 2, "node {n} holds both writes");
    }
    assert!(!net.view_of(2).holds(d));
    let (net, d) = split_units(Rule::SPEC);
    assert!(!net.view_of(1).read.contains(&d), "the spec as written: node 1 finds D");
}

/// Split units under each part of `Rule::FIX` taken away: none finds D at node 1.
#[test]
fn addresses_split_units_need_each_part_of_the_fix() {
    for rule in [Rule { cover: Cover::RecordChain, ..Rule::FIX }, Rule { reached_stubs: false, ..Rule::FIX }, Rule { giver_judges_stubs: false, ..Rule::FIX }] {
        let (net, d) = split_units(rule);
        assert!(!net.view_of(1).read.contains(&d), "{rule:?}");
    }
}

/// Case 2, node roots: nodes 0 and 1 of one account hold D, minted with I (which the account
/// reads), from their own roots alone. Each gets the other's write.
#[test]
fn addresses_node_roots_share_the_dependent() {
    let (mut net, a) = net(3);
    net.rule = Some(Rule::FIX);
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

/// Case 3 and issues/public-read-through-holders.md: P is public, D minted with P; a stranger
/// (node 1) redeems a locator to D naming P and reads it, and still reads it once D is promoted
/// (the public reads through P's record grant). Without the public's role through holders it
/// stops reading at the promotion.
#[test]
fn addresses_a_stranger_reads_a_public_things_dependent_after_promotion() {
    for through in [true, false] {
        let (mut net, a) = net(2);
        net.rule = Some(Rule { public_through_holders: through, ..Rule::FIX });
        let p = net.make(0, None, a[0]);
        net.write(0, p, Op::Grant(a[0], Some(Role::Admin)));
        net.write(0, p, Op::Grant(PUBLIC, Some(Role::Read)));
        let d = net.make(0, Some(p), p);
        net.write(0, d, Op::Value);
        net.nodes[1].locators.insert((p, d));
        let root1 = net.nodes[1].root;
        net.write(1, root1, Op::Strong(d, true));
        net.settle();
        assert_eq!(values(&net, 1, d), 1, "the stranger reads D");
        net.write(0, d, Op::Promote);
        net.write(0, d, Op::Value);
        net.settle();
        assert_eq!(net.check(), Vec::<String>::new());
        assert_eq!(values(&net, 1, d), if through { 2 } else { 0 }, "through holders: {through}");
    }
}

/// Case 4, a sync-only referrer: G (node 1's) holds sync on I and strongly references D, minted
/// with I. Node 1 keeps D unread, its kept unit filled by node 0, which reads D, and reads none
/// of it.
#[test]
fn addresses_a_sync_only_referrer_keeps_the_dependent_unread() {
    let (mut net, a) = net(2);
    net.rule = Some(Rule::FIX);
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

/// Promotion seen by one reader first: nodes 0 and 1 of one account read D, minted with it;
/// node 0 promotes D and writes it. Node 1 gets both: the account still covers D at node 0.
#[test]
fn addresses_a_promotion_one_reader_missed_still_shares() {
    let (mut net, a) = net(2);
    net.rule = Some(Rule::FIX);
    let (t1, root1) = (net.nodes[1].thing, net.nodes[1].root);
    let g = net.write(0, a[0], Op::Grant(t1, Some(Role::Admin)));
    net.tell(1, g);
    net.write(1, root1, Op::Strong(a[0], true));
    let d = net.make(0, Some(a[0]), a[0]);
    net.settle();
    net.write(0, d, Op::Promote);
    net.write(0, d, Op::Value);
    net.settle();
    assert_eq!(net.check(), Vec::<String>::new());
    assert_eq!(values(&net, 1, d), 1);
}

/// Random histories agree with the oracle under the design; without wanted things they do not.
#[test]
fn addresses_histories_agree_and_each_control_fails() {
    histories(0..16, &[Rule { wanted: false, ..Rule::FIX }]);
}

/// `addresses_histories_*` over more seeds (`OSIS_HELD_SEEDS`, default 300).
#[test]
#[ignore]
fn addresses_histories_large() {
    let n: u64 = std::env::var("OSIS_HELD_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    histories(0..n, &[Rule { cover: Cover::Independent, ..Rule::FIX }, Rule { public_through_holders: false, ..Rule::FIX }, Rule { wanted: false, ..Rule::FIX }]);
}

fn histories(seeds: std::ops::Range<u64>, controls: &[Rule]) {
    let fails = |rule: Rule| -> Vec<(u64, Vec<String>)> {
        seeds.clone().map(|s| (s, history(s, 4, 60, rule).check())).filter(|(_, f)| !f.is_empty()).collect()
    };
    let fix = fails(Rule::FIX);
    assert!(fix.is_empty(), "{:?}", fix.first());
    // The other parts of `Rule::FIX` fail the hand worlds alone: the histories tell every
    // grantee its grants.
    for &control in controls {
        let f = fails(control);
        eprintln!("{control:?}: {} of {} seeds fail", f.len(), seeds.end - seeds.start);
        assert!(!f.is_empty() || std::env::var("OSIS_HELD_SHOW").is_ok(), "{control:?} fails nothing");
    }
}

/// By hand: one history (`OSIS_HELD_SEED`) printed with each node's view, the oracle's and the
/// first step count at which the check fails.
#[test]
#[ignore]
fn addresses_show() {
    let seed: u64 = std::env::var("OSIS_HELD_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(0);
    let net = history(seed, 4, 60, Rule::FIX);
    for n in 0..net.nodes.len() {
        eprintln!("node {n} thing {} root {}\n view {:?}\n oracle {:?}\n has {:?} kept {:?}", net.nodes[n].thing, net.nodes[n].root, net.view_of(n), net.oracle(n), net.nodes[n].has, net.nodes[n].kept);
    }
    eprintln!("parents {:?}", net.parent);
    for (i, c) in net.commits.iter().enumerate() {
        eprintln!("  {i}: {c:?}");
    }
    eprintln!("{:?}", net.check());
    let first = (1..=60).find(|&k| !history(seed, 4, k, Rule::FIX).check().is_empty());
    eprintln!("first failing step count: {first:?}");
}


// Under the epoch direction (`Rule::CRED`, notes/carriage-design.md): no promotion, opens per
// sharing point (minted with a key, or holding a grant other than its record grant), and the
// holders on a held or reached thing's roster followed as stubs.

/// Split units under `CRED`.
#[test]
fn cred_split_units_share_the_dependent() {
    let (net, d) = split_units(Rule::CRED);
    assert_eq!(net.check(), Vec::<String>::new());
    for n in 0..2 {
        assert_eq!(values(&net, n, d), 2, "node {n} holds both writes");
    }
}

/// A grant on D one reader has not seen: nodes 0 and 1 of one account read D, minted with the
/// account; node 0 grants node 2's account read on D (D becomes a sharing point at node 0 alone)
/// and writes D, then removes the grant (a sharing point no more at node 0) and writes again.
/// Node 1 gets every write: the account covers D at both whatever each has seen.
#[test]
fn cred_a_grant_one_reader_missed_still_shares() {
    let (mut net, a) = net(3);
    net.rule = Some(Rule::CRED);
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
/// learning R's grant to U, which lives on R and which no node reading U holds: under `CRED` node
/// 1 follows R as a stub because X's roster names it, and opens R by U's claim key at R's head.
/// Without holder stubs node 1 never reads X (main carries R's grant under U's unit).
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
fn cred_a_holders_grant_travels_under_the_holders_unit() {
    let (net, x) = holder_chain(Rule::CRED);
    assert_eq!(net.check(), Vec::<String>::new());
    assert_eq!(values(&net, 1, x), 1, "node 1 reads X through U and R");
    let (net, x) = holder_chain(Rule { holder_stubs: false, ..Rule::CRED });
    assert_eq!(values(&net, 1, x), 0, "no holder stubs: X is out of reach");
}

/// Random histories under `CRED`, told and untold, agree with the oracle; opens per key-minted
/// thing and no wanted things fail.
#[test]
fn cred_histories_agree_and_each_control_fails() {
    cred_histories(0..16, &[Rule { opens: Opens::KeyMinted, ..Rule::CRED }, Rule { wanted: false, ..Rule::CRED }]);
}

/// `cred_histories_*` over more seeds (`OSIS_HELD_SEEDS`, default 300).
#[test]
#[ignore]
fn cred_histories_large() {
    let n: u64 = std::env::var("OSIS_HELD_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    cred_histories(0..n, &[Rule { opens: Opens::KeyMinted, ..Rule::CRED }, Rule { wanted: false, ..Rule::CRED }, Rule { holder_stubs: false, ..Rule::CRED }, Rule { cover: Cover::RecordChain, ..Rule::CRED }]);
}

fn cred_histories(seeds: std::ops::Range<u64>, controls: &[Rule]) {
    let fails = |rule: Rule, tell: bool| -> Vec<(u64, Vec<String>)> {
        seeds.clone().map(|s| (s, history_told(s, 4, 60, rule, tell).check())).filter(|(_, f)| !f.is_empty()).collect()
    };
    for tell in [true, false] {
        let f = fails(Rule::CRED, tell);
        assert!(f.is_empty(), "tell {tell}: {:?}", f.first());
    }
    for &control in controls {
        let f: usize = [true, false].map(|t| fails(control, t).len()).iter().sum();
        eprintln!("{control:?}: {f} of {} histories fail", 2 * (seeds.end - seeds.start));
        assert!(f > 0 || std::env::var("OSIS_HELD_SHOW").is_ok(), "{control:?} fails nothing");
    }
}
