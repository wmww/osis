//! Deleting by link (spec/sync-compaction.md §1 Freed links): the freed judgment over random
//! small worlds (reuse, two units, hostile links to the other thing's pieces, nodes lacking
//! blobs), drops interleaved with judging, and scripted cases.
use held_model::freed::*;
use held_model::gen::Rng;
use std::collections::BTreeSet;

/// Drops, and bodies held again (fetched again, or arriving anew), interleaved with freed-set
/// steps until nothing moves; checks at every drop or delete that no source the node holds of the
/// link's thing reaches the piece (P1) and that the piece is the thing's, held or not (P3).
/// A body held again while its links wait is what judging at the drop, rather than when the
/// delete is sent, gets wrong.
fn run(w: &mut World, rng: &mut Rng, drops: &mut Vec<(usize, usize)>) {
    let mut again = Vec::new();
    loop {
        let pending: Vec<(usize, Thing, Link)> = w.nodes.iter().enumerate().flat_map(|(n, s)| s.freed.iter().map(move |(t, l)| (n, *t, l.clone()))).collect();
        if !drops.is_empty() && (pending.is_empty() || rng.chance(30)) {
            let (n, s) = drops.remove(rng.below(drops.len() as u64) as usize);
            w.drop_source(n, s);
            if rng.chance(25) {
                again.push((n, s));
            }
            continue;
        }
        if !again.is_empty() && rng.chance(20) {
            let (n, s) = again.remove(rng.below(again.len() as u64) as usize);
            w.nodes[n].held.insert(s);
            continue;
        }
        let mut moved = false;
        for (n, t, l) in pending {
            if !w.nodes[n].freed.contains(&(t, l.clone())) {
                continue;
            }
            let reach = w.held_reach(n, t);
            let k = w.deleted.len();
            moved |= w.step(n, t, &l) != Step::Waits;
            for d in &w.deleted[k..] {
                assert!(!reach.contains(&d.piece), "P1: node {n} deleted piece {} a held source of thing {t} reaches", d.piece);
                assert!(w.pieces[d.piece].thing == d.thing, "P3: node {n} deleted piece {} of another thing through thing {t}'s link (checked: {})", d.piece, d.checked);
            }
        }
        if !moved && drops.is_empty() && again.is_empty() {
            break;
        }
    }
}

/// The pieces of `thing` node `n`'s held sources of it reach through pieces of `thing` alone (a
/// walk of its freed set stops at another thing's piece).
fn own_reach(w: &World, n: usize, thing: Thing) -> BTreeSet<Pid> {
    let mut out = BTreeSet::new();
    let mut todo: Vec<Pid> = w.nodes[n].held.iter().filter(|s| w.sources[**s].thing == thing).flat_map(|s| w.sources[*s].links.iter().map(|l| l.piece)).collect();
    while let Some(p) = todo.pop() {
        if w.pieces[p].thing == thing && out.insert(p) {
            todo.extend(w.pieces[p].kids.iter().map(|l| l.piece));
        }
    }
    out
}

/// P2: once settled, a piece of a thing that no node's held source of the thing reaches, and
/// that only pieces and sources of its thing link, is gone under each unit wherever a node whose
/// sources reached it (`before`, `own_reach` at the start) and that has nothing left waiting
/// writes that unit, and gone from that node's blobs.
fn check_gone(w: &World, before: &[BTreeSet<(Thing, Pid)>]) {
    for (pid, p) in w.pieces.iter().enumerate() {
        let reached = (0..w.nodes.len()).any(|n| w.held_reach(n, p.thing).contains(&pid));
        let honest = w.sources.iter().filter(|s| s.links.iter().any(|l| l.piece == pid)).all(|s| s.thing == p.thing) && w.pieces.iter().filter(|q| q.kids.iter().any(|l| l.piece == pid)).all(|q| q.thing == p.thing);
        if reached || !honest {
            continue;
        }
        for (n, s) in w.nodes.iter().enumerate() {
            if !before[n].contains(&(p.thing, pid)) || !s.freed.is_empty() {
                continue;
            }
            // a held source of another thing reaching it may have fetched it again
            let fetched = [1, 2].into_iter().any(|t| w.held_reach(n, t).contains(&pid));
            assert!(fetched || !s.blobs.contains(&pid), "P2: piece {pid} of thing {} freed everywhere, still held by node {n}", p.thing);
            for g in &w.unit_tids[&p.thing] {
                assert!(!(s.unit_tids.contains(g) && w.entries.contains(&(*g, pid))), "P2: piece {pid} of thing {} freed everywhere, walked by node {n} writing unit {g}, still there", p.thing);
            }
        }
    }
}

// Random worlds: every node drops a random subset of what it holds.
#[test]
fn freed_judgment_random_worlds() {
    let (mut deletes, mut waits, mut hostile) = (0, 0, 0);
    for seed in 0..3000 {
        let (mut w, mut rng) = world(seed);
        let before: Vec<BTreeSet<(Thing, Pid)>> = (0..w.nodes.len()).map(|n| [1, 2].into_iter().flat_map(|t| own_reach(&w, n, t).into_iter().map(move |p| (t, p))).collect()).collect();
        let mut drops = Vec::new();
        for (n, s) in w.nodes.iter().enumerate() {
            for src in &s.held {
                if rng.chance(60) {
                    drops.push((n, *src));
                }
            }
        }
        run(&mut w, &mut rng, &mut drops);
        check_gone(&w, &before);
        deletes += w.deleted.len();
        waits += w.nodes.iter().map(|s| s.freed.len()).sum::<usize>();
        hostile += w.sources.iter().filter(|s| s.links.iter().any(|l| w.pieces[l.piece].thing != s.thing)).count();
    }
    // the generator reaches deletes, waiting judgments and links to the other thing's pieces
    assert!(deletes > 1000 && waits > 0 && hostile > 50, "coverage: {deletes} deletes, {waits} waits, {hostile} hostile");
}

fn piece(w: &mut World, thing: Thing, kids: Vec<Link>) -> Link {
    let id = w.pieces.len();
    w.pieces.push(Piece { thing, kids });
    for g in w.unit_tids[&thing].clone() {
        w.entries.insert((g, id));
    }
    Link { piece: id }
}

fn base() -> World {
    let mut w = World::default();
    w.unit_tids.insert(1, vec![1, 2]);
    w.unit_tids.insert(2, vec![1]);
    w
}

fn node(w: &World, held: &[usize], unit_tids: &[Unit]) -> NodeState {
    let mut s = NodeState { held: held.iter().copied().collect(), unit_tids: unit_tids.iter().copied().collect(), ..Default::default() };
    s.blobs = (0..w.pieces.len()).collect();
    s
}

// Two bodies share a chunk under their own nodes: dropping the first deletes its node, keeps the
// shared chunk; dropping the second then deletes the rest.
#[test]
fn a_shared_piece_stays_while_a_held_body_links_it() {
    let mut w = base();
    let c = piece(&mut w, 1, vec![]);
    let n1 = piece(&mut w, 1, vec![c.clone()]);
    let n2 = piece(&mut w, 1, vec![c.clone()]);
    w.sources = vec![Source { thing: 1, links: vec![n1] }, Source { thing: 1, links: vec![n2] }];
    w.nodes = vec![node(&w, &[0, 1], &[1, 2])];
    w.drop_source(0, 0);
    w.settle(&mut Rng::new(1));
    assert!(w.entries.contains(&(1, c.piece)) && !w.entries.contains(&(1, 1)) && w.entries.contains(&(1, 2)));
    w.drop_source(0, 1);
    w.settle(&mut Rng::new(1));
    assert!(w.entries.is_empty(), "{:?}", w.entries);
    assert!(w.nodes[0].blobs.is_empty());
}

// A body dropped and held again before its links' deletes are sent keeps its pieces: the link
// is judged when its delete is sent, not at the drop.
#[test]
fn body_held_again_before_the_delete_keeps_its_pieces() {
    let mut w = base();
    let c = piece(&mut w, 1, vec![]);
    let n = piece(&mut w, 1, vec![c.clone()]);
    w.sources = vec![Source { thing: 1, links: vec![n.clone()] }];
    w.nodes = vec![node(&w, &[0], &[1, 2])];
    w.drop_source(0, 0);
    w.nodes[0].held.insert(0);
    w.settle(&mut Rng::new(1));
    assert_eq!(w.entries.len(), 4, "{:?}", w.entries);
    assert!(w.nodes[0].freed.is_empty());
}

// A writer of thing 1 links thing 2's node: dropping its body drops and deletes nothing of thing
// 2 at a node holding the node (its salt is thing 2's), and holding it keeps nothing of thing 2
// alive.
#[test]
fn a_link_to_another_things_piece_deletes_and_keeps_nothing() {
    let mut w = base();
    let c = piece(&mut w, 2, vec![]);
    let n = piece(&mut w, 2, vec![c.clone()]);
    w.entries.insert((2, n.piece)); // logged under thing 1's other unit too
    w.sources = vec![Source { thing: 2, links: vec![n.clone()] }, Source { thing: 1, links: vec![n.clone()] }];
    w.nodes = vec![node(&w, &[0, 1], &[1, 2])];
    w.drop_source(0, 1);
    w.settle(&mut Rng::new(1));
    assert!(w.entries.contains(&(1, n.piece)) && w.entries.contains(&(1, c.piece)), "thing 1's link deleted thing 2's pieces");
    assert!(w.nodes[0].blobs.contains(&n.piece), "thing 1's link dropped thing 2's bytes");
    w.drop_source(0, 0);
    w.nodes[0].held.insert(1); // thing 1's body held again: keeps nothing of thing 2
    w.settle(&mut Rng::new(1));
    assert!(!w.entries.contains(&(1, n.piece)) && !w.entries.contains(&(1, c.piece)));
    assert!(w.entries.contains(&(2, n.piece)), "thing 2's walk leaves thing 1's unit 2 alone");
}

// A writer of thing 1 frames a thing 1 node whose child is thing 2's chunk; a node writing unit 1
// (carrying both things) holds the node but not the chunk. Dropping thing 1's body deletes the
// node; the chunk's delete names thing 1's piece salt, which thing 2's chunk does not bear.
#[test]
fn an_unheld_chunk_of_another_thing_is_not_deleted() {
    let mut w = base();
    let c = piece(&mut w, 2, vec![]);
    let n = piece(&mut w, 1, vec![c.clone()]);
    w.sources = vec![Source { thing: 1, links: vec![n.clone()] }];
    let mut s = node(&w, &[0], &[1]);
    s.blobs.remove(&c.piece);
    w.nodes = vec![s];
    w.drop_source(0, 0);
    w.settle(&mut Rng::new(1));
    assert!(!w.entries.contains(&(1, n.piece)), "thing 1's node deleted");
    assert!(w.entries.contains(&(1, c.piece)), "thing 2's chunk kept");
    assert!(w.nodes[0].freed.is_empty());
}

// Thing 1 under units 1 and 2: a node writing unit 1 only deletes unit 1's entry; unit 2's
// stays until a writer of unit 2 walks it.
#[test]
fn delete_is_per_unit_entry() {
    let mut w = base();
    let c = piece(&mut w, 1, vec![]);
    w.sources = vec![Source { thing: 1, links: vec![c.clone()] }];
    w.nodes = vec![node(&w, &[0], &[1]), node(&w, &[0], &[2])];
    w.drop_source(0, 0);
    w.settle(&mut Rng::new(1));
    assert_eq!(w.entries, BTreeSet::from([(2, c.piece)]));
    w.drop_source(1, 0);
    w.settle(&mut Rng::new(1));
    assert!(w.entries.is_empty());
}

// A deleter lacking a freed node fetches it, then deletes below it; with no copy anywhere its
// subtree waits.
#[test]
fn deleter_missing_a_node_fetches_it_or_waits() {
    let mut w = base();
    let c = piece(&mut w, 1, vec![]);
    let n = piece(&mut w, 1, vec![c.clone()]);
    w.sources = vec![Source { thing: 1, links: vec![n.clone()] }];
    let mut s = node(&w, &[0], &[1, 2]);
    s.blobs.clear();
    w.nodes = vec![s];
    let mut lost = w.clone();
    w.drop_source(0, 0);
    w.settle(&mut Rng::new(1));
    assert!(w.entries.is_empty(), "fetched from the peer, then deleted");
    // every copy of the node gone: the chunk below it stays, the link waits
    lost.entries.retain(|e| e.1 != n.piece);
    lost.drop_source(0, 0);
    lost.settle(&mut Rng::new(1));
    assert!(lost.entries.contains(&(1, c.piece)) && lost.nodes[0].freed.len() == 1);
}
