//! Small worlds walked whole over the rules themselves: every order in which a few nodes act and sync.
//! Each weaker rule must break the invariant it is named for.

use super::{commit, key, of, person, thing, tid};
use crate::{BoxOf, Counts, Heard, Readers, Record, RoleLog, Roster, Said, Seal, ThingKeys, World, due, may_carry, missing, plan, world};
use osis_base::{Actor, CommitId, KeyId};
use osis_schema::core_types::KemKey;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::Hash;
use std::sync::Arc;

/// Every state reached from `first`, or the first invariant one breaks.
fn walk<S: Clone + Eq + Hash>(first: S, step: impl Fn(&S) -> Result<Vec<S>, &'static str>) -> Result<usize, &'static str> {
    let (mut seen, mut go) = (HashSet::from([first.clone()]), vec![first]);
    while let Some(s) = go.pop() {
        for t in step(&s)? {
            if seen.insert(t.clone()) {
                go.push(t);
            }
        }
    }
    Ok(seen.len())
}

fn record(n: u64, by: u8) -> Record {
    Record { n, floor: 0, derived: false, kem: KemKey::X25519MlKem768(Vec::new()), commits: [commit(by)].into() }
}

// ---- a removal through actors and rings ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum Rule {
    Built,
    /// Seals an actor whatever its keys lead back to.
    Naive,
    /// Looks one box deep only.
    OneDeep,
    /// Seals to one current key of an actor, where it has several.
    Single,
    /// Rotates no actor until it is written, which here is never.
    Lazy,
}

struct Node {
    writes: Vec<u8>,
    /// The things it is granted read on itself.
    on: Vec<u8>,
}

/// `reads`: (actor, thing), over things 1..; `on`: the thing P reads until it is removed.
struct Case {
    things: u8,
    reads: Vec<(u8, u8)>,
    nodes: Vec<Node>,
    on: u8,
    by_itself: bool,
    /// Rotations made for no reason.
    spurious: u8,
    /// A node does all it owes in one go, but that this many times one stops after any commit. None: it
    /// may stop after every one.
    stops: Option<u8>,
    most: usize,
    /// Whether a writer of a ring may rotate it unheard: it seals to a key of the other thing that is old
    /// already, so P opens the new key until the next rotation (KRC_cycle_race).
    unheard: bool,
    rule: Rule,
}

const P: Actor = Actor::Key(osis_base::KeyActorId([99; 32]));

/// A role commit: a key of `x` and what it supersedes, or boxes added there; the removal of P.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Commit {
    x: u8,
    by: usize,
    made: Option<(u64, BTreeSet<KeyId>)>,
    boxes: Vec<Seal>,
    removes: bool,
    /// Made by a writer that held the removal, or over an actor's key so made.
    safe: bool,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct State {
    commits: Vec<Commit>,
    knows: Vec<u32>,
    spurious: u8,
    stopped: u8,
}

impl State {
    fn with(&self, c: Commit) -> State {
        let mut s = self.clone();
        s.knows[c.by] |= 1 << s.commits.len();
        s.commits.push(c);
        s
    }
    fn known(&self, knows: u32) -> impl Iterator<Item = (u8, &Commit)> {
        (0u8..).zip(&self.commits).filter(move |(i, _)| knows & (1 << i) != 0)
    }
}

impl Case {
    fn readers(&self, x: u8, gone: bool) -> Readers {
        let mut r: Readers = self.reads.iter().filter(|e| e.1 == x).map(|e| (thing(e.0), 0)).collect();
        r.extend((0u8..).zip(&self.nodes).filter(|n| n.1.on.contains(&x)).map(|n| (person(n.0), 0)));
        if x == self.on && !gone {
            r.insert(P, 0);
        }
        r
    }
    fn world(&self, s: &State, knows: u32) -> World {
        let mut w = World::new();
        for (i, c) in s.known(knows) {
            let t = of(&mut w, c.x);
            if let Some((n, supersedes)) = &c.made {
                t.records.insert(key(i), record(*n, i));
                t.superseded.extend(supersedes);
            }
            for b in &c.boxes {
                t.boxes.entry(b.key).or_default().insert((b.actor, b.to.clone()));
            }
        }
        w
    }
    /// What `who` opens by the boxes of the commits `knows`, and node `node` by the keys it made.
    fn opens(&self, s: &State, knows: u32, who: &Actor, node: Option<usize>) -> BTreeSet<KeyId> {
        let mut open: BTreeSet<KeyId> = s.known(knows).filter(|(_, c)| c.made.is_some() && Some(c.by) == node).map(|(i, _)| key(i)).collect();
        loop {
            let before = open.len();
            for b in s.known(knows).flat_map(|(_, c)| &c.boxes) {
                if b.actor == *who || !b.to.is_empty() && b.to.is_subset(&open) {
                    open.insert(b.key);
                }
            }
            if open.len() == before {
                return open;
            }
        }
    }
    fn gone(s: &State, knows: u32) -> bool {
        s.known(knows).any(|(_, c)| c.removes)
    }

    /// What rotating `x` would box, under the case's rule: each choice it leaves.
    fn planned(&self, w: &World, x: u8, gone: bool) -> Vec<Vec<(Actor, BTreeSet<KeyId>)>> {
        let readers = self.readers(x, gone);
        let mut boxes = plan(w, &tid(x), &readers, false).boxes;
        for a in readers.keys() {
            let Some(m) = a.thing().filter(|_| !boxes.iter().any(|b| b.0 == *a)) else { continue };
            let current = w[&m].current();
            let one_back = |k: &KeyId| w[&m].boxes.get(k).is_some_and(|b| b.iter().any(|(a, _)| *a == thing(x)));
            if self.rule == Rule::Naive || self.rule == Rule::OneDeep && !current.iter().any(one_back) {
                boxes.push((*a, current));
            }
        }
        if self.rule != Rule::Single {
            return vec![boxes];
        }
        let mut out = vec![Vec::new()];
        for (a, to) in boxes {
            let choices: Vec<BTreeSet<KeyId>> = if to.is_empty() { vec![to] } else { to.into_iter().map(|k| BTreeSet::from([k])).collect() };
            out = out.into_iter().flat_map(|b| choices.iter().map(move |c| [b.clone(), vec![(a, c.clone())]].concat())).collect();
        }
        out
    }
    fn rotate(&self, s: &State, node: usize, x: u8, removes: bool) -> Vec<State> {
        let w = self.world(s, s.knows[node]);
        let gone = removes || Self::gone(s, s.knows[node]);
        let p = plan(&w, &tid(x), &self.readers(x, gone), false);
        let made_safe = |k: &KeyId| s.commits[usize::from(k.0[0])].safe;
        let safe = x == self.on && gone || self.reads.iter().filter(|e| e.1 == x).any(|e| w[&tid(e.0)].current().iter().any(made_safe));
        let id = key(s.commits.len() as u8);
        self.planned(&w, x, gone).into_iter().map(|boxes| {
            let boxes = boxes.into_iter().map(|(actor, to)| Seal { key: id, actor, to }).collect();
            s.with(Commit { x, by: node, made: Some((p.n, p.supersedes.clone())), boxes, removes, safe })
        }).collect()
    }
    /// Whether a rotation of `x` is due at `node`, and the boxes it owes there.
    fn duty(&self, s: &State, node: usize, x: u8) -> (bool, Vec<Seal>) {
        let w = self.world(s, s.knows[node]);
        let readers = self.readers(x, x == self.on && Self::gone(s, s.knows[node]));
        let roster = Roster { thing: &tid(x), readers: &readers, author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
        let me = person(node as u8);
        let mine = self.opens(s, s.knows[node], &me, Some(node));
        let idle = self.rule == Rule::Lazy && self.reads.iter().any(|e| e.0 == x);
        let due = due(&w, &roster, Some(&|k| mine.contains(k))).is_some();
        (due && !idle, missing(&w, &roster, |k| mine.contains(k)))
    }
    /// What `node` may do next of all it owes: a rotation before a box.
    fn owed(&self, s: &State, node: usize) -> Vec<State> {
        let duties: Vec<_> = self.nodes[node].writes.iter().map(|x| (*x, self.duty(s, node, *x))).collect();
        let rotations: Vec<State> = duties.iter().filter(|d| d.1.0).flat_map(|d| self.rotate(s, node, d.0, false)).collect();
        if !rotations.is_empty() {
            return rotations;
        }
        duties.into_iter().filter(|d| !d.1.1.is_empty()).map(|(x, (_, boxes))| s.with(Commit { x, by: node, made: None, boxes, removes: false, safe: false })).collect()
    }
    /// `s` after a node's commit, and after all it owes then (`stops`).
    fn after(&self, s: State, node: usize) -> Vec<State> {
        let Some(stops) = self.stops else { return vec![s] };
        let (mut out, mut go) = (Vec::new(), vec![s]);
        while let Some(s) = go.pop() {
            let next = if s.commits.len() < 20 { self.owed(&s, node) } else { Vec::new() };
            if next.is_empty() {
                out.push(s);
                continue;
            }
            if s.stopped < stops {
                out.push(State { stopped: s.stopped + 1, ..s });
            }
            go.extend(next);
        }
        out
    }

    fn walk(&self) -> Result<usize, &'static str> {
        let mut first = State { commits: Vec::new(), knows: vec![(1 << self.things) - 1; self.nodes.len()], spurious: 0, stopped: 0 };
        for x in 1..=self.things {
            let boxes = self.readers(x, false).into_keys().map(|actor| Seal { key: key(x - 1), actor, to: actor.thing().map(|t| key(t.as_bytes()[0] - 1)).into_iter().collect() }).collect();
            first.commits.push(Commit { x, by: usize::MAX, made: Some((1, BTreeSet::new())), boxes, removes: false, safe: false });
        }
        walk(first, |s| self.step(s))
    }
    fn step(&self, s: &State) -> Result<Vec<State>, &'static str> {
        let all = (1u32 << s.commits.len()) - 1;
        let p = self.opens(s, all, &P, None);
        if !self.unheard && s.known(all).any(|(i, c)| c.made.is_some() && c.safe && p.contains(&key(i))) {
            return Err("NoRegress");
        }
        if (1..=self.things).any(|x| s.commits.iter().filter(|c| c.x == x && c.made.is_some()).count() >= self.most) {
            return Err("Bounded");
        }
        let removed = Self::gone(s, all);
        let mut next = Vec::new();
        for (n, node) in self.nodes.iter().enumerate() {
            next.extend(self.owed(s, n));
            if s.spurious < self.spurious {
                next.extend(node.writes.iter().flat_map(|x| self.rotate(s, n, *x, false)).map(|t| State { spurious: s.spurious + 1, ..t }));
            }
            if !removed && node.writes.contains(&self.on) {
                next.extend(if self.by_itself { vec![s.with(Commit { x: self.on, by: n, made: None, boxes: Vec::new(), removes: true, safe: false })] } else { self.rotate(s, n, self.on, true) });
            }
            next = next.into_iter().flat_map(|t| if t.commits.last().is_some_and(|c| c.by == n) { self.after(t, n) } else { vec![t] }).collect();
        }
        if removed && s.knows.iter().all(|k| *k == all) && (0..self.nodes.len()).all(|n| self.owed(s, n).is_empty()) {
            let w = self.world(s, all);
            for x in 1..=self.things {
                let keys = &w[&tid(x)];
                if keys.current().iter().any(|k| p.contains(k)) {
                    return Err("Excluded");
                }
                if keys.current().iter().any(|k| !self.readers(x, true).keys().all(|a| keys.boxes[k].iter().any(|b| b.0 == *a))) {
                    return Err("BothWays");
                }
            }
        }
        for n in 0..self.nodes.len() {
            for m in n + 1..self.nodes.len() {
                let both = s.knows[n] | s.knows[m];
                let mut t = s.clone();
                (t.knows[n], t.knows[m]) = (both, both);
                next.push(t);
            }
        }
        Ok(next)
    }
}

/// A node per thing given, writing it by a grant of its own.
fn each(things: &[u8]) -> Vec<Node> {
    things.iter().map(|x| Node { writes: vec![*x], on: vec![*x] }).collect()
}
/// P reads 1, 1 reads 2, 2 reads 3.
fn chain() -> Case {
    Case { things: 3, reads: vec![(1, 2), (2, 3)], nodes: each(&[1, 2, 3]), on: 1, by_itself: false, spurious: 0, stops: None, most: 5, unheard: false, rule: Rule::Built }
}
/// P reads 1, which two nodes write; 1 reads 2.
fn two_writers() -> Case {
    Case { things: 2, reads: vec![(1, 2)], nodes: each(&[1, 1, 2]), spurious: 1, most: 7, ..chain() }
}
/// 1 and 2 read each other; P reads 2.
fn ring() -> Case {
    Case { things: 2, reads: vec![(1, 2), (2, 1)], nodes: each(&[1, 2]), on: 2, ..chain() }
}
/// 1 reads 2, 2 reads 3, 3 reads 1; P reads 2.
fn ring_of_three() -> Case {
    Case { things: 3, reads: vec![(1, 2), (2, 3), (3, 1)], on: 2, ..chain() }
}
/// 1 and 2 read each other, and two nodes write 1 only through 2; P reads 2.
fn ring_written_through() -> Case {
    let node = || Node { writes: vec![1, 2], on: vec![2] };
    Case { nodes: vec![node(), node()], stops: Some(1), spurious: 1, most: 12, unheard: true, ..ring() }
}

// spec/keys.md, Properties: at rest the removed party opens no current key, every reading actor is boxed
// at each, and no thing rotates without end
#[test]
fn a_removal_settles_and_shuts_the_party_out() {
    for (name, case) in [
        ("chain", chain()),
        ("chain, by itself", Case { by_itself: true, ..chain() }),
        ("two writers", two_writers()),
        ("ring", ring()),
        ("ring, by itself", Case { by_itself: true, ..ring() }),
        ("ring of three", ring_of_three()),
        ("a ring written through one of its own", ring_written_through()),
    ] {
        let walked = case.walk();
        assert!(walked.is_ok_and(|n| n > 5), "{name}: {walked:?}");
    }
}

// KRC_chain_lazy, KRC_conc_single, KRC_cycle_naive, KRC_cycle3_one, KRC_ringw_plain
#[test]
fn a_weaker_rotation_fails() {
    let with = |rule, case: Case| Case { rule, ..case }.walk();
    assert_eq!(with(Rule::Lazy, chain()), Err("Excluded"));
    assert_eq!(with(Rule::Single, two_writers()), Err("NoRegress"));
    assert!(matches!(with(Rule::Naive, ring()), Err("NoRegress" | "Bounded")));
    assert!(matches!(with(Rule::OneDeep, ring_of_three()), Err("NoRegress" | "Bounded")));
    // the rule built, by writers that never finish what a rotation leaves them owing (spec/keys.md §5)
    assert_eq!(Case { stops: None, ..ring_written_through() }.walk(), Err("Bounded"));
}

// ---- one read key through a fork ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum ForkRule {
    Built,
    /// A key counts wherever it is held.
    AllCount,
    /// A history carries whatever its writer opens.
    CarryAll,
    /// A history carries what counts here alone.
    CarryCounting,
}

/// The ends: A removes B, B removes A, and B leaves on its own side, which voids its removal.
const ENDS: [u8; 3] = [101, 102, 103];

#[derive(Clone, PartialEq, Eq, Hash)]
struct ForkKey {
    supersedes: BTreeSet<KeyId>,
    boxes: BTreeSet<u8>,
    /// Its commit's basis.
    basis: Vec<CommitId>,
    /// The end it is made with, if any.
    end: Option<u8>,
    history: BTreeSet<u8>,
}

/// Parties 0 (A), 1 (B) and 2 (C, who takes a side: 0 or 1, or none: 2).
#[derive(Clone, PartialEq, Eq, Hash)]
struct Fork {
    keys: Vec<ForkKey>,
    /// Per party, the keys and the ends it holds.
    holds: [(BTreeSet<u8>, BTreeSet<u8>); 3],
    side: u8,
    /// (key, writer, what its reading applied)
    writes: BTreeSet<(u8, u8, BTreeSet<u8>)>,
}

impl Fork {
    /// The commit a key is made in is its end's, where it has one.
    fn commit_of(&self, k: u8) -> CommitId {
        self.keys[usize::from(k)].end.map_or(commit(k), commit)
    }
    fn reading(&self, n: usize) -> BTreeSet<u8> {
        let ends = &self.holds[n].1;
        let [a, b, left] = ENDS;
        let only = |e: u8| ends.iter().copied().filter(|x| *x == e).collect();
        match n {
            _ if ends.contains(&left) => only(a),
            0 => only(a),
            1 => only(b),
            _ if ends.contains(&a) && ends.contains(&b) => only(ENDS[usize::from(self.side.min(1))]),
            _ => ends.clone(),
        }
    }
    fn pending(&self, n: usize) -> bool {
        n == 2 && self.side == 2 && self.holds[2].1.contains(&ENDS[0]) && self.holds[2].1.contains(&ENDS[1]) && !self.holds[2].1.contains(&ENDS[2])
    }
    fn out(reading: &BTreeSet<u8>, n: usize) -> bool {
        n < 2 && reading.contains(&ENDS[1 - n])
    }
    fn log(&self, n: usize) -> RoleLog {
        let mut log = RoleLog::default();
        for k in &self.holds[n].0 {
            let key = &self.keys[usize::from(*k)];
            log.add(self.commit_of(*k), key.basis.clone(), Vec::new(), key.end.is_some());
        }
        log
    }
    fn counting(&self, n: usize, rule: ForkRule) -> ThingKeys {
        let (log, reading) = (self.log(n), self.reading(n));
        let mut t = ThingKeys::default();
        for k in &self.holds[n].0 {
            if rule == ForkRule::AllCount || log.counts(&self.commit_of(*k), |c| reading.contains(&c.0[0])) == Counts::Yes {
                let x = &self.keys[usize::from(*k)];
                t.records.insert(key(*k), Record { commits: [self.commit_of(*k)].into(), ..record(1, 0) });
                t.superseded.extend(&x.supersedes);
                t.boxes.insert(key(*k), x.boxes.iter().map(|p| (person(*p), BTreeSet::new())).collect());
            }
        }
        t
    }
    fn opens(&self, n: usize) -> BTreeSet<u8> {
        let mut open: BTreeSet<u8> = (0u8..).zip(&self.keys).filter(|(_, k)| k.boxes.contains(&(n as u8))).map(|x| x.0).collect();
        loop {
            let more: BTreeSet<u8> = open.iter().flat_map(|k| &self.keys[usize::from(*k)].history).copied().collect();
            if more.is_subset(&open) {
                return open;
            }
            open.extend(more);
        }
    }
    fn due(&self, n: usize, rule: ForkRule) -> bool {
        let reading = self.reading(n);
        let readers: Readers = (0..3).filter(|p| !Self::out(&reading, *p)).map(|p| (person(p as u8), 0)).collect();
        let world = World::from([(tid(1), std::sync::Arc::new(self.counting(n, rule)))]);
        let open = self.opens(n);
        let roster = Roster { thing: &tid(1), readers: &readers, author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
        due(&world, &roster, Some(&|k| open.contains(&k.0[0]))).is_some()
            // the model's: a removal applied here that a current key was not made knowing
            || rule == ForkRule::AllCount && world[&tid(1)].records.iter().filter(|(k, _)| world[&tid(1)].current().contains(k)).any(|(_, r)| reading.iter().any(|e| !r.commits.iter().flat_map(|c| self.log(n).ends(c).unwrap()).collect::<BTreeSet<_>>().contains(&commit(*e))))
    }
    /// What an entry made by `n` at a key resting on `at` may hold of its earlier keys.
    fn carried(&self, n: usize, at: &BTreeSet<CommitId>, rule: ForkRule) -> BTreeSet<u8> {
        let (log, left) = (self.log(n), self.holds[n].1.contains(&ENDS[2]));
        let void = |c: &CommitId| left && c.0[0] == ENDS[1] && rule != ForkRule::CarryCounting;
        self.opens(n).intersection(&self.holds[n].0).copied().filter(|k| rule == ForkRule::CarryAll || may_carry(&log.ends(&self.commit_of(*k)).unwrap(), at, void)).collect()
    }
    fn rotate(&self, n: usize, end: Option<u8>, rule: ForkRule) -> Fork {
        let mut s = self.clone();
        s.holds[n].1.extend(end);
        let reading = s.reading(n);
        let t = self.counting(n, rule);
        let id = self.keys.len() as u8;
        let basis = self.log(n).newest(|_| true, |c| reading.contains(&c.0[0]));
        let rests: BTreeSet<CommitId> = reading.iter().map(|e| commit(*e)).collect();
        s.keys.push(ForkKey { supersedes: t.current(), boxes: (0..3).filter(|p| !Self::out(&reading, usize::from(*p))).collect(), basis, end, history: self.carried(n, &rests, rule) });
        s.holds[n].0.insert(id);
        s
    }

    fn step(&self, rule: ForkRule) -> Result<Vec<Fork>, &'static str> {
        let [a, b, left] = ENDS;
        if self.keys.len() >= 7 {
            return Err("Bounded");
        }
        let ended = self.holds.iter().any(|h| h.1.contains(&left));
        let opens: Vec<BTreeSet<u8>> = (0..3).map(|n| self.opens(n)).collect();
        if self.writes.iter().any(|(k, _, r)| r.contains(&a) && opens[1].contains(k) || r.contains(&b) && !ended && opens[0].contains(k)) {
            return Err("NoOpen");
        }
        let mut next = Vec::new();
        let mut quiet = self.holds[0] == self.holds[1] && self.holds[1] == self.holds[2];
        for n in 0..3 {
            let (reading, ends) = (self.reading(n), &self.holds[n].1);
            let acts = !self.pending(n) && !Self::out(&reading, n);
            if n < 2 && self.holds.iter().all(|h| !h.1.contains(&ENDS[n])) && !ends.contains(&left) {
                next.push(self.rotate(n, Some(ENDS[n]), rule));
            }
            if n == 1 && ends.contains(&a) && ends.contains(&b) && !ended {
                let mut t = self.clone();
                t.holds[1].1.insert(left);
                next.push(t);
            }
            let due = self.due(n, rule);
            if acts && due {
                quiet = false;
                next.push(self.rotate(n, None, rule));
            }
            let current: Vec<u8> = self.counting(n, rule).current().into_iter().map(|k| k.0[0]).collect();
            if acts && !due && self.writes.len() < 2 {
                next.extend(current.iter().map(|k| { let mut t = self.clone(); t.writes.insert((*k, n as u8, reading.clone())); t }));
            }
            // an earlier key a write names, added to a current one's history
            for k in current.iter().filter(|k| !self.pending(n) && opens[n].contains(k)) {
                let rests = self.log(n).ends(&self.commit_of(*k)).unwrap();
                for j in self.carried(n, &rests, rule) {
                    if j != *k && !self.keys[usize::from(*k)].history.contains(&j) && self.writes.iter().any(|w| w.0 == j) {
                        quiet = false;
                        let mut t = self.clone();
                        t.keys[usize::from(*k)].history.insert(j);
                        next.push(t);
                    }
                }
            }
            for m in n + 1..3 {
                let mut t = self.clone();
                let both = (&self.holds[n].0 | &self.holds[m].0, &self.holds[n].1 | &self.holds[m].1);
                (t.holds[n], t.holds[m]) = (both.clone(), both);
                next.push(t);
            }
        }
        next.extend((0..3).map(|side| Fork { side, ..self.clone() }));
        if quiet && ended && self.holds[0].1.contains(&a) && !self.writes.iter().all(|(k, by, _)| *by == 1 || opens[0].contains(k) && opens[2].contains(k)) {
            return Err("EndKeeps");
        }
        Ok(next)
    }
}

fn fork(rule: ForkRule) -> Result<usize, &'static str> {
    let first = ForkKey { supersedes: BTreeSet::new(), boxes: BTreeSet::from([0, 1, 2]), basis: Vec::new(), end: None, history: BTreeSet::new() };
    let holds = || (BTreeSet::from([0]), BTreeSet::new());
    walk(Fork { keys: vec![first], holds: [holds(), holds(), holds()], side: 0, writes: BTreeSet::new() }, |s| s.step(rule))
}

// spec/keys.md §1; Counts, §7 (FK_rule, FKC_any, FKC_carryall, FKC_carrycounts): through a fork and its
// end nobody opens a write made where it is removed, the sides do not rotate against each other, and
// what the third party wrote on the losing side is read after
#[test]
fn a_fork_keeps_its_sides_keys_apart() {
    let walked = fork(ForkRule::Built);
    assert!(walked.is_ok_and(|n| n > 1000), "{walked:?}");
    assert_eq!(fork(ForkRule::AllCount), Err("Bounded"));
    assert_eq!(fork(ForkRule::CarryAll), Err("NoOpen"));
    assert_eq!(fork(ForkRule::CarryCounting), Err("EndKeeps"));
}

// ---- a hostile writer of an actor ----

/// A key: its thing, what it supersedes, its boxes.
type Made = (u8, BTreeSet<KeyId>, Vec<(Actor, BTreeSet<KeyId>)>);

/// Thing 1 (an actor W writes) is read by 2, 2 by 3; person n writes thing n. Everyone sees everything.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
struct Hostile {
    keys: Vec<Made>,
    removed: bool,
    signed: usize,
    rotated: [usize; 3],
}

const W: Actor = P;

impl Hostile {
    fn readers(&self, x: u8) -> Readers {
        let mut r = Readers::from([(person(x), 0)]);
        r.extend((x > 1).then(|| (thing(x - 1), 0)));
        r.extend((x == 1 && !self.removed).then_some((W, 0)));
        r
    }
    fn world(&self) -> World {
        let mut w = World::new();
        for (i, (x, supersedes, boxes)) in (0u8..).zip(&self.keys) {
            let t = of(&mut w, *x);
            t.records.insert(key(i), record(1, i));
            t.superseded.extend(supersedes);
            t.boxes.insert(key(i), boxes.iter().cloned().collect());
        }
        w
    }
    fn opens(&self, who: &Actor) -> BTreeSet<KeyId> {
        let mut open = BTreeSet::new();
        for _ in 0..3 {
            for (i, (_, _, boxes)) in (0u8..).zip(&self.keys) {
                if boxes.iter().any(|(a, to)| a == who || !to.is_empty() && to.is_subset(&open)) {
                    open.insert(key(i));
                }
            }
        }
        open
    }
    /// `last`: a writer rotates only once it opens no current key.
    fn due(&self, x: u8, last: bool) -> bool {
        let (w, open) = (self.world(), self.opens(&person(x)));
        let blind = !w[&tid(x)].current().iter().any(|k| open.contains(k));
        let roster = Roster { thing: &tid(x), readers: &self.readers(x), author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
        due(&w, &roster, Some(&|k| open.contains(k) || last && !blind)).is_some()
    }
    fn made(&self, x: u8) -> Hostile {
        let mut s = self.clone();
        let p = plan(&self.world(), &tid(x), &self.readers(x), false);
        s.keys.push((x, p.supersedes, p.boxes));
        s.rotated[usize::from(x - 1)] += 1;
        s
    }
    fn step(&self, most: usize, last: bool) -> Result<Vec<Hostile>, &'static str> {
        let due: Vec<u8> = (1..=3).filter(|x| self.due(*x, last)).collect();
        let w = self.world();
        if due.is_empty() {
            for x in 1..=3u8 {
                let (keys, open) = (&w[&tid(x)], self.opens(&person(x)));
                let below = if x > 1 { self.opens(&person(x - 1)) } else { BTreeSet::new() };
                let asked = |k: &KeyId| keys.boxes[k].iter().all(|(_, to)| to.is_subset(&below));
                if !keys.current().iter().all(|k| open.contains(k) && asked(k)) {
                    return Err("Live");
                }
                if self.removed && keys.current().iter().any(|k| self.opens(&W).contains(k)) {
                    return Err("Heal");
                }
            }
        }
        if self.rotated[0] > self.signed + 1 || self.rotated[1] > 2 * self.signed + 1 || self.rotated[2] > self.rotated[1] {
            return Err("Work");
        }
        let mut next: Vec<Hostile> = due.into_iter().map(|x| self.made(x)).collect();
        if !self.removed {
            next.push(Hostile { removed: true, ..self.clone() }.made(1));
            for boxes in [vec![(W, BTreeSet::new())], vec![(W, BTreeSet::new()), (person(1), BTreeSet::new())]].into_iter().filter(|_| self.signed < most) {
                for supersedes in [BTreeSet::new(), w[&tid(1)].current()] {
                    let mut s = self.clone();
                    s.keys.push((1, supersedes, boxes.clone()));
                    s.signed += 1;
                    next.push(s);
                }
            }
        }
        Ok(next)
    }
}

fn hostile(last: bool) -> Result<usize, &'static str> {
    let first = (1..=3).fold(Hostile::default(), |mut s, x| {
        let boxes = s.readers(x).into_keys().map(|a| (a, a.thing().map(|_| key(x - 2)).into_iter().collect())).collect();
        s.keys.push((x, BTreeSet::new(), boxes));
        s
    });
    walk(first, |s| s.step(2, last))
}

// spec/keys.md §4 Due (HR_rule, HRC_all): a hostile writer's records lock nobody out for longer than the
// next honest rotation, cost one each, and its removal heals; not so where a writer rotates only once it
// opens no current key at all
#[test]
fn a_hostile_writers_keys_heal() {
    let walked = hostile(false);
    assert!(walked.is_ok_and(|n| n > 100), "{walked:?}");
    assert_eq!(hostile(true), Err("Live"));
}

// ---- a thing above a forked actor ----

/// The forked actor M, which P reads on A's side and Q on B's; its keys K0 (before), KA (which A, P and Q
/// open) and KB (B, P and Q), each side's counting on its side alone.
const M: u8 = 100;
const K0: u8 = 200;
const KA: u8 = 201;
const KB: u8 = 202;

/// A role commit on thing `x`: a key with its boxes, or one box added at a key.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Put {
    x: u8,
    made: Option<(KeyId, u64, usize, BTreeSet<KeyId>)>,
    boxes: BTreeSet<(KeyId, Actor, BTreeSet<KeyId>)>,
}

/// What P (0) and Q (1) hold, and the boxes a hostile writer added.
type Sides = ([BTreeSet<Put>; 2], usize);

struct Over {
    /// Per thing, the things that read it.
    reads: &'static [(u8, &'static [u8])],
    /// Q never holds KA's record.
    blind: bool,
    /// How many boxes a writer valid on both sides adds for M, at any key, sealed to any key of M.
    junk: usize,
    /// A key counts by its own thing's commits alone.
    own: bool,
}

impl Over {
    fn world(&self, n: usize, held: &BTreeSet<Put>) -> World {
        let m = |k: u8, old: &[u8]| Said { supersedes: old.iter().map(|k| key(*k)).collect(), records: [(key(k), record(u64::from(k), k))].into(), ..Said::default() };
        let (mine, theirs) = if n == 0 { (KA, KB) } else { (KB, KA) };
        let mut actor = Heard { said: vec![m(K0, &[]), m(mine, &[K0])] };
        if !(self.blind && n == 1) {
            actor.said.push(Said { own: Counts::No, ..m(theirs, &[K0]) });
        }
        let mut heard = BTreeMap::from([(tid(M), Arc::new(actor))]);
        for (x, _) in self.reads {
            let mut said: Vec<Said> = Vec::new();
            for p in held.iter().filter(|p| p.x == *x) {
                let records = p.made.iter().map(|(k, n, _, _)| (*k, record(*n, 0))).collect();
                said.push(Said { supersedes: p.made.iter().flat_map(|m| &m.3).copied().collect(), records, boxes: p.boxes.iter().map(|(k, a, to)| BoxOf { key: *k, actor: *a, to: to.clone(), untrue: false }).collect(), ..Said::default() });
            }
            heard.insert(tid(*x), Arc::new(Heard { said }));
        }
        let mut w = world(&heard);
        if self.own {
            for (x, _) in self.reads {
                let mut t = ThingKeys::default();
                heard[&tid(*x)].said.iter().for_each(|s| t.add(s, Counts::Yes, |_, _| Counts::Yes));
                w.insert(tid(*x), Arc::new(t));
            }
        }
        w
    }
    fn step(&self, n: usize, held: &BTreeSet<Put>, x: u8, by: &[u8]) -> Option<BTreeSet<Put>> {
        let w = self.world(n, held);
        let readers: Readers = by.iter().map(|m| (thing(*m), 0)).collect();
        let roster = Roster { thing: &tid(x), readers: &readers, author_reads: &|_| true, passed: &|_| true, coming: &|_| false };
        let put = if due(&w, &roster, None).is_some() {
            let p = plan(&w, &tid(x), &readers, false);
            let id = KeyId(osis_base::hash::hash(format!("{x} {} {n} {:?}", p.n, p.supersedes).as_bytes()));
            Put { x, made: Some((id, p.n, n, p.supersedes)), boxes: p.boxes.into_iter().map(|(a, to)| (id, a, to)).collect() }
        } else {
            let boxes: BTreeSet<_> = missing(&w, &roster, |_| true).into_iter().map(|s| (s.key, s.actor, s.to)).collect();
            (!boxes.is_empty()).then_some(Put { x, made: None, boxes })?
        };
        Some(held.iter().cloned().chain([put]).collect())
    }
    fn next(&self, (held, junk): &Sides) -> Result<Vec<Sides>, &'static str> {
        let both: BTreeSet<Put> = held[0].union(&held[1]).cloned().collect();
        let made = |x: u8| both.iter().filter(|p| p.x == x && p.made.is_some()).count();
        if self.reads.iter().any(|(x, _)| made(*x) >= 7 + 3 * junk) {
            return Err("Bounded");
        }
        for p in &both {
            let Some((_, _, by, _)) = &p.made else { continue };
            let removed = BTreeSet::from([key(K0), key(if *by == 0 { KB } else { KA })]);
            if p.boxes.iter().any(|(_, a, to)| *by < 2 && *a == thing(M) && to.is_subset(&removed)) {
                return Err("NoOpen");
            }
        }
        let mut next: Vec<Sides> = Vec::new();
        for (x, by) in self.reads {
            for n in 0..2 {
                if let Some(h) = self.step(n, &held[n], *x, by) {
                    let mut t = held.clone();
                    t[n] = h;
                    next.push((t, *junk));
                }
            }
        }
        if *junk < self.junk {
            for (x, k) in both.iter().filter_map(|p| Some((p.x, p.made.as_ref()?.0))) {
                for m in [K0, KA, KB] {
                    let put = Put { x, made: None, boxes: BTreeSet::from([(k, thing(M), BTreeSet::from([key(m)]))]) };
                    let keyed: Vec<Put> = both.iter().filter(|p| p.made.as_ref().is_some_and(|y| y.0 == k)).cloned().collect();
                    next.push((held.clone().map(|h| h.into_iter().chain([put.clone()]).chain(keyed.clone()).collect()), junk + 1));
                }
            }
        }
        if held[0] != held[1] {
            next.push(([both.clone(), both], *junk));
        } else if next.is_empty() || *junk < self.junk && self.reads.iter().all(|(x, by)| (0..2).all(|n| self.step(n, &held[n], *x, by).is_none())) {
            for (n, held) in held.iter().enumerate() {
                let w = self.world(n, held);
                for (x, by) in self.reads {
                    let keys = &w[&tid(*x)];
                    if keys.current().is_empty() || keys.current().iter().any(|k| by.iter().any(|m| !keys.boxes.get(k).is_some_and(|b| b.iter().any(|b| b.0 == thing(*m))))) {
                        return Err("Rest");
                    }
                }
            }
        }
        Ok(next)
    }
    fn walk(&self) -> Result<usize, &'static str> {
        let first: BTreeSet<Put> = self.reads.iter().map(|(x, by)| {
            let to = |m: u8| BTreeSet::from([key(if m == M { K0 } else { m })]);
            Put { x: *x, made: Some((key(*x), 1, 9, BTreeSet::new())), boxes: by.iter().map(|m| (key(*x), thing(*m), to(*m))).collect() }
        }).collect();
        walk(([first.clone(), first], 0), |s| self.next(s))
    }
}

// spec/keys.md §1 Counts: things above a forked actor, at any height and in a ring, come to rest with a key
// of their own on each side, which the party that side removed does not open; also where a node
// never holds the other side's record, and where a writer valid on both sides adds boxes sealed to
// either
#[test]
fn what_a_forked_actor_reads_has_keys_per_side() {
    const ONE: &[(u8, &[u8])] = &[(1, &[M])];
    #[allow(clippy::type_complexity)]
    let worlds: [(&str, &[(u8, &[u8])], bool, usize); 5] = [("one", ONE, false, 0), ("two", &[(1, &[M]), (2, &[1])], false, 0), ("ring", &[(1, &[M, 2]), (2, &[M, 1])], false, 0), ("no record", ONE, true, 0), ("hostile", ONE, false, 2)];
    for (name, reads, blind, junk) in worlds {
        let over = |own| Over { reads, blind, junk, own }.walk();
        let built = over(false);
        assert!(built.is_ok_and(|n| n > 2), "{name}: {built:?}");
        assert_eq!(over(true), Err("Bounded"), "{name}");
    }
}
