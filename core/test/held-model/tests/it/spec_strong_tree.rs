//! Removing a strong cheaply (held_model::strong_tree): P5 of notes/reference-models.md
//! (held-model strong_tree).
use held_model::gen::Rng;
use held_model::strong_tree::*;

fn cost(t: &mut Tree, f: impl FnOnce(&mut Tree)) -> u64 {
    let w = t.work;
    f(t);
    t.work - w
}

/// The P5 shapes at size `n`, each a fresh tree; returns the work of the one edit measured.
/// - fan-in: root -> r_i -> P for n referrers; remove a non-tree referrer, then P's tree edge.
/// - below: P's other referrers are its own children (P -> c_i -> P) and one outside b; remove
///   P's tree edge.
/// - alt: root -> a -> v, root -> b -> v, v -> n leaves; remove a -> v.
/// - deep: root -> a -> v, root -> c_1 -> ... -> c_n -> v; remove a -> v.
/// - release: root -> v -> n leaves; remove root -> v.
/// - add: the release shape's root -> v added last.
fn p5_counts(n: T, anc: bool) -> [u64; 7] {
    let mut t = Tree::new(false, anc);
    for i in 1..=n {
        t.add(0, i);
        t.add(i, n + 1);
    }
    let fan_nontree = cost(&mut t, |t| t.remove(n, n + 1));
    let fan_tree = cost(&mut t, |t| t.remove(1, n + 1));
    assert_eq!(t.held, t.reach());

    // P = 1, a = 2, children 3..n+3, b = n+3 (scanned last).
    let mut t = Tree::new(false, anc);
    t.add(0, 2);
    t.add(2, 1);
    for c in 3..n + 3 {
        t.add(1, c);
        t.add(c, 1);
    }
    t.add(0, n + 3);
    t.add(n + 3, 1);
    let below = cost(&mut t, |t| t.remove(2, 1));
    assert_eq!(t.held, t.reach());

    let mut t = Tree::new(false, anc);
    t.add(0, 1);
    t.add(1, 3);
    t.add(0, 2);
    t.add(2, 3);
    for l in 4..n + 4 {
        t.add(3, l);
    }
    let alt = cost(&mut t, |t| t.remove(1, 3));
    assert_eq!(t.held, t.reach());

    let mut t = Tree::new(false, anc);
    t.add(0, 1);
    t.add(1, 2);
    t.add(0, 3);
    for c in 3..n + 2 {
        t.add(c, c + 1);
    }
    t.add(n + 2, 2);
    let deep = cost(&mut t, |t| t.remove(1, 2));
    assert_eq!(t.held, t.reach());

    let mut t = Tree::new(false, anc);
    for l in 2..n + 2 {
        t.add(1, l);
    }
    let add = cost(&mut t, |t| t.add(0, 1));
    let add_held = cost(&mut t, |t| t.add(0, 2));
    let release = cost(&mut t, |t| t.remove(0, 1));
    assert_eq!(t.held, t.reach());
    [fan_nontree, fan_tree, below, alt, deep, release, add + 0 * add_held]
}

/// P5: work (edges examined and tree steps) at n and 10n. Removing a non-tree referrer and the
/// tree edge of a popular target with referrers outside costs the same at both sizes, as does a
/// tree edge with a shallow alternative when the target's other referrers are tried first
/// (`ancestor_step`); a released or newly reached subtree costs its size. Grows with the wrong
/// thing: a tree edge whose target's other referrers sit below it (fan-in), and an alternative
/// path found by walking a deep parent chain (depth).
#[test]
fn p5_work_counts() {
    let names = ["fan-in non-tree", "fan-in tree edge", "referrers below", "alt path", "deep alt", "release", "add subtree"];
    for anc in [true, false] {
        let (a, b) = (p5_counts(50, anc), p5_counts(500, anc));
        eprintln!("p5 ancestor_step={anc}: {}", names.iter().zip(a.iter().zip(&b)).map(|(n, (x, y))| format!("{n} {x}/{y}")).collect::<Vec<_>>().join(", "));
        assert_eq!(a[0], b[0]);
        assert_eq!(a[1], b[1]);
        assert!(b[2] >= 9 * a[2], "referrers below grows with fan-in");
        assert!(b[5] >= 9 * a[5] && b[5] <= 11 * a[5], "release is its size");
        assert!(b[6] >= 9 * a[6] && b[6] <= 11 * a[6], "add is the subtree");
        if anc {
            assert_eq!(a[3], b[3], "alt path with the ancestor step");
            assert!(b[4] >= 9 * a[4], "deep alt grows with depth");
        } else {
            assert!(b[3] >= 9 * a[3], "alt path without it marks the subtree");
        }
    }
}


/// P5: the spanning tree with re-anchoring agrees with from-scratch reachability after every edit
/// of random edit sequences with cycles and self-strongs (a cycle no root reaches goes whole).
#[test]
fn p5_tree_matches_reach_random() {
    let mut r = Rng::new(0);
    for i in 0..400 {
        let mut t = Tree::new(false, i % 2 == 0);
        for _ in 0..80 {
            let (u, v) = (r.below(7) as T, 1 + r.below(6) as T);
            if r.chance(55) {
                t.add(u, v);
            } else {
                t.remove(u, v);
            }
            assert_eq!(t.held, t.reach());
            assert!(t.consistent());
        }
    }
}

/// P5 needs the re-attach step: without it (`naive`, "drop the subtree if no referrer is outside"),
/// root -> v -> d and root -> d with d first reached through v, removing root -> v drops d, which
/// root still reaches.
#[test]
fn p5_subtree_drop_needs_reattaching() {
    for naive in [true, false] {
        let mut t = Tree::new(naive, true);
        t.add(0, 1);
        t.add(1, 2);
        t.add(0, 2);
        t.remove(0, 1);
        assert_eq!(t.held.contains(&2), !naive);
        assert_eq!(t.held == t.reach(), !naive);
    }
}
