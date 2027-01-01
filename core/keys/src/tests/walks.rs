//! Small worlds walked whole over the rules themselves: every order in which a few nodes act and sync.
//! Each weaker rule must break the invariant it is named for.

use super::{Succeeded, aid, aids, commit, key, plain_actors, act, view, by_admin};
use crate::{Actors, Behind, Counts, Grants, Readers, Record, RoleLog, Said, SealOf, SeedSeals, SeedTo, ThingKeys, due, may_carry, missing, plan};
use osis_base::{ActorId, ActingKeyId, CommitId, KeyId, Role};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::Hash;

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
    Record { n, floor: 0, derived: false, commits: [commit(by)].into() }
}

// ---- a revoke through actors and rings ----

#[derive(Clone, Copy, PartialEq, Debug)]
enum Rule {
    Built,
    /// Seals an actor whatever its keys lead back to.
    Naive,
    /// Looks one seal deep only.
    OneDeep,
    /// Seals to one current key of an actor, where it has several.
    Single,
    /// Replaces no actor's keys that is behind another, which here is never.
    Lazy,
}

struct Node {
    /// The things whose actors' keys it replaces: those it is granted admin on.
    on: Vec<u8>,
}

/// Things 1.., each with an actor of its number, one key for every level. `reads`: (actor, thing), an actor's grant on a thing;
/// `on`: the thing P is on until it is revoked. So an actor's seed is sealed to who is granted on its thing, by their own keys.
struct Case {
    things: u8,
    reads: Vec<(u8, u8)>,
    nodes: Vec<Node>,
    on: u8,
    /// Whether P leaves by itself, with no succession.
    by_itself: bool,
    /// Successions made for no reason.
    spurious: u8,
    /// A node does all it owes in one go, but that this many times one stops after any commit. None: it
    /// may stop after every one.
    stops: Option<u8>,
    most: usize,
    rule: Rule,
}

/// Node n is the actor of this number, by the one key of it.
const PERSON: u8 = 100;
const P: u8 = 99;

/// New keys of the actor of `x`, or seals of its seeds added; the revoke of P.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Commit {
    x: u8,
    by: usize,
    /// The keys it replaces.
    made: Option<BTreeSet<u8>>,
    seals: Vec<(u8, u8, BTreeSet<u8>)>,
    revokes: bool,
    /// Made by a writer that held the revoke, or over an actor's key so made.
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

fn number(k: &ActingKeyId) -> u8 {
    (0..=255).find(|n| aid(*n) == *k).unwrap()
}
fn who(t: &ActorId) -> u8 {
    t.as_bytes()[0]
}

impl Case {
    fn roles(&self, x: u8, gone: bool) -> BTreeMap<ActorId, Role> {
        let mut r: BTreeMap<ActorId, Role> = self.reads.iter().filter(|e| e.1 == x).map(|e| (act(e.0), Role::Admin)).collect();
        r.extend((PERSON..).zip(&self.nodes).filter(|n| n.1.on.contains(&x)).map(|n| (act(n.0), Role::Admin)));
        r.extend((x == self.on && !gone).then_some((act(P), Role::Admin)));
        r
    }
    fn held(&self, s: &State, knows: u32) -> (Actors, SeedSeals) {
        let mut actors = plain_actors(&[P]);
        actors.extend(plain_actors(&(PERSON..).zip(&self.nodes).map(|n| n.0).collect::<Vec<_>>()));
        let mut seeds = SeedSeals::new();
        for x in 1..=self.things {
            let next: Vec<Succeeded> = s.known(knows).filter(|(_, c)| c.x == x).filter_map(|(i, c)| Some(by_admin(i, &c.made.as_ref().filter(|m| !m.is_empty())?.iter().copied().collect::<Vec<_>>()))).collect();
            actors.insert(act(x), view(x - 1, &next, &[]));
        }
        for (_, c) in s.known(knows) {
            for (k, a, to) in &c.seals {
                std::sync::Arc::make_mut(seeds.entry(act(c.x)).or_default()).entry(aid(*k)).or_default().insert((act(*a), to.iter().map(|k| aid(*k)).collect()));
            }
        }
        (actors, seeds)
    }
    /// The keys `who` opens by the seals of the commits `knows`, and node `node` those it made.
    fn opens(&self, s: &State, knows: u32, who: u8, node: Option<usize>) -> BTreeSet<u8> {
        let mut open: BTreeSet<u8> = s.known(knows).filter(|(_, c)| c.made.is_some() && Some(c.by) == node).map(|x| x.0).chain([who]).collect();
        loop {
            let before = open.len();
            for (k, _, to) in s.known(knows).flat_map(|(_, c)| &c.seals) {
                if to.is_subset(&open) {
                    open.insert(*k);
                }
            }
            if open.len() == before {
                return open;
            }
        }
    }
    fn gone(s: &State, knows: u32) -> bool {
        s.known(knows).any(|(_, c)| c.revokes)
    }

    /// Whom new keys of `x` would be sealed to, under the case's rule: each choice it leaves.
    fn planned(&self, b: &Behind) -> Vec<Vec<(u8, BTreeSet<u8>)>> {
        let mut seals = b.planned(Role::Admin, None);
        for a in b.roles.keys().filter(|a| !seals.iter().any(|s| s.0 == **a)).copied().collect::<Vec<_>>() {
            let current = b.actors[&a].current(Role::Admin);
            let one_back = |k: &ActingKeyId| b.seeds[&a].get(k).is_some_and(|s| s.iter().any(|(a, _)| a == b.actor));
            if self.rule == Rule::Naive || self.rule == Rule::OneDeep && !current.iter().any(one_back) {
                seals.push((a, current.clone()));
            }
        }
        let seals: Vec<(u8, BTreeSet<u8>)> = seals.iter().map(|(a, to)| (who(a), to.iter().map(number).collect())).collect();
        if self.rule != Rule::Single {
            return vec![seals];
        }
        let mut out = vec![Vec::new()];
        for (a, to) in seals {
            out = out.into_iter().flat_map(|b| to.iter().map(move |k| [b.clone(), vec![(a, BTreeSet::from([*k]))]].concat())).collect();
        }
        out
    }
    /// The successions of the actor of `x` that `node` may write: none where it lacks a current key.
    fn replace(&self, s: &State, node: usize, x: u8, revokes: bool) -> Vec<State> {
        let (actors, seeds) = self.held(s, s.knows[node]);
        let gone = revokes || Self::gone(s, s.knows[node]);
        let current: BTreeSet<u8> = actors[&act(x)].current(Role::Admin).iter().map(number).collect();
        if !current.is_subset(&self.opens(s, s.knows[node], PERSON + node as u8, Some(node))) {
            return Vec::new();
        }
        let made_safe = |k: &ActingKeyId| s.commits[usize::from(number(k))].safe;
        let safe = x == self.on && gone || self.reads.iter().filter(|e| e.1 == x).any(|e| actors[&act(e.0)].current(Role::Admin).iter().any(made_safe));
        let id = s.commits.len() as u8;
        let roles = self.roles(x, gone);
        self.planned(&Behind { actor: &act(x), roles: &roles, seeds: &seeds, actors: &actors, unread: &BTreeSet::new() }).into_iter().map(|seals| {
            let seals = seals.into_iter().map(|(a, to)| (id, a, to)).collect();
            s.with(Commit { x, by: node, made: Some(current.clone()), seals, revokes, safe })
        }).collect()
    }
    /// Whether the keys of `x`'s actor are due at `node`, and the seals it owes there.
    fn duty(&self, s: &State, node: usize, x: u8) -> (bool, Vec<SeedTo>) {
        let (actors, seeds) = self.held(s, s.knows[node]);
        let roles = self.roles(x, x == self.on && Self::gone(s, s.knows[node]));
        let mine = self.opens(s, s.knows[node], PERSON + node as u8, Some(node));
        let mine = |k: &ActingKeyId| mine.contains(&number(k));
        let b = Behind { actor: &act(x), roles: &roles, seeds: &seeds, actors: &actors, unread: &BTreeSet::new() };
        if !b.dues(|_| false, mine, |_, to| to.iter().all(mine)).is_empty() {
            return (!(self.rule == Rule::Lazy && self.reads.iter().any(|e| e.0 == x)), Vec::new());
        }
        (false, b.missing(&BTreeMap::new(), mine))
    }
    /// What `node` may do next of all it owes: new keys before a seal.
    fn owed(&self, s: &State, node: usize) -> Vec<State> {
        let duties: Vec<_> = self.nodes[node].on.iter().map(|x| (*x, self.duty(s, node, *x))).collect();
        let replaced: Vec<State> = duties.iter().filter(|d| d.1.0).flat_map(|d| self.replace(s, node, d.0, false)).collect();
        if !replaced.is_empty() {
            return replaced;
        }
        let seals = |m: Vec<SeedTo>| m.into_iter().map(|t| (number(&t.key), who(&t.actor), t.to.iter().map(number).collect())).collect();
        duties.into_iter().filter(|d| !d.1.1.is_empty()).map(|(x, (_, m))| s.with(Commit { x, by: node, made: None, seals: seals(m), revokes: false, safe: false })).collect()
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
            let own = |a: u8| BTreeSet::from([if a <= self.things { a - 1 } else { a }]);
            let seals = self.roles(x, false).keys().map(who).map(|a| (x - 1, a, own(a))).collect();
            first.commits.push(Commit { x, by: usize::MAX, made: Some(BTreeSet::new()), seals, revokes: false, safe: false });
        }
        walk(first, |s| self.step(s))
    }
    fn step(&self, s: &State) -> Result<Vec<State>, &'static str> {
        let all = (1u32 << s.commits.len()) - 1;
        let p = self.opens(s, all, P, None);
        if s.known(all).any(|(i, c)| c.made.is_some() && c.safe && p.contains(&i)) {
            return Err("NoRegress");
        }
        if (1..=self.things).any(|x| s.commits.iter().filter(|c| c.x == x && c.made.is_some()).count() >= self.most) {
            return Err("Bounded");
        }
        let revoked = Self::gone(s, all);
        let mut next = Vec::new();
        for (n, node) in self.nodes.iter().enumerate() {
            next.extend(self.owed(s, n));
            if s.spurious < self.spurious {
                next.extend(node.on.iter().flat_map(|x| self.replace(s, n, *x, false)).map(|t| State { spurious: s.spurious + 1, ..t }));
            }
            if !revoked && node.on.contains(&self.on) {
                next.extend(if self.by_itself { vec![s.with(Commit { x: self.on, by: n, made: None, seals: Vec::new(), revokes: true, safe: false })] } else { self.replace(s, n, self.on, true) });
            }
            next = next.into_iter().flat_map(|t| if t.commits.last().is_some_and(|c| c.by == n) { self.after(t, n) } else { vec![t] }).collect();
        }
        if revoked && s.knows.iter().all(|k| *k == all) && (0..self.nodes.len()).all(|n| self.owed(s, n).is_empty()) {
            let (actors, seeds) = self.held(s, all);
            for x in 1..=self.things {
                let current = actors[&act(x)].current(Role::Admin);
                if current.iter().any(|k| p.contains(&number(k))) {
                    return Err("Excluded");
                }
                if current.iter().any(|k| !self.roles(x, true).keys().all(|a| seeds[&act(x)][k].iter().any(|b| b.0 == *a))) {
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

/// A node per thing given, an admin of it by a grant of its own.
fn each(things: &[u8]) -> Vec<Node> {
    things.iter().map(|x| Node { on: vec![*x] }).collect()
}
/// P is on 1, 1 on 2, 2 on 3.
fn chain() -> Case {
    Case { things: 3, reads: vec![(1, 2), (2, 3)], nodes: each(&[1, 2, 3]), on: 1, by_itself: false, spurious: 0, stops: None, most: 5, rule: Rule::Built }
}
/// P is on 1, as two nodes are; 1 on 2.
fn two_writers() -> Case {
    Case { things: 2, reads: vec![(1, 2)], nodes: each(&[1, 1, 2]), spurious: 1, most: 7, ..chain() }
}
/// 1 and 2 are on each other; P on 2.
fn ring() -> Case {
    Case { things: 2, reads: vec![(1, 2), (2, 1)], nodes: each(&[1, 2]), on: 2, ..chain() }
}
/// 1 is on 2, 2 on 3, 3 on 1; P on 2.
fn ring_of_three() -> Case {
    Case { things: 3, reads: vec![(1, 2), (2, 3), (3, 1)], on: 2, ..chain() }
}

// spec/actors.md, Properties: at rest the revoked party opens no current key of any actor, everyone granted has a seal
// of each, and no actor's keys are replaced without end
#[test]
fn a_revoke_settles_and_shuts_the_party_out() {
    for (name, case) in [
        ("chain", chain()),
        ("chain, by itself", Case { by_itself: true, ..chain() }),
        ("two writers", two_writers()),
        ("ring", ring()),
        ("ring, by itself", Case { by_itself: true, ..ring() }),
        ("ring of three", ring_of_three()),
    ] {
        let walked = case.walk();
        assert!(walked.is_ok_and(|n| n > 5), "{name}: {walked:?}");
    }
}

#[test]
fn a_weaker_rule_fails() {
    let with = |rule, case: Case| Case { rule, ..case }.walk();
    assert_eq!(with(Rule::Lazy, chain()), Err("Excluded"));
    assert_eq!(with(Rule::Single, two_writers()), Err("NoRegress"));
    assert!(matches!(with(Rule::Naive, ring()), Err("NoRegress" | "Bounded")));
    assert!(matches!(with(Rule::OneDeep, ring_of_three()), Err("NoRegress" | "Bounded")));
}

// ---- one data key through a fork ----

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

/// The ends: A revokes B, B revokes A, and B leaves on its own side, which voids its revoke.
const ENDS: [u8; 3] = [101, 102, 103];

#[derive(Clone, PartialEq, Eq, Hash)]
struct ForkKey {
    supersedes: BTreeSet<KeyId>,
    seals: BTreeSet<u8>,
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
                t.seals.insert(key(*k), x.seals.iter().map(|p| (act(*p), aids(&[*p]))).collect());
            }
        }
        t
    }
    fn opens(&self, n: usize) -> BTreeSet<u8> {
        let mut open: BTreeSet<u8> = (0u8..).zip(&self.keys).filter(|(_, k)| k.seals.contains(&(n as u8))).map(|x| x.0).collect();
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
        let readers: Readers = (0..3).filter(|p| !Self::out(&reading, *p)).map(|p| (act(p as u8), 0)).collect();
        let t = self.counting(n, rule);
        let open = self.opens(n);
        due(&t, &Grants { readers: &readers, rotator_reads: &|_| true }, &plain_actors(&[0, 1, 2]), Some(&|k| open.contains(&k.0[0]))).is_some()
            // the model's: a revoke applied here that a current key was not made knowing
            || rule == ForkRule::AllCount && t.records.iter().filter(|(k, _)| t.current().contains(k)).any(|(_, r)| reading.iter().any(|e| !r.commits.iter().flat_map(|c| self.log(n).ends(c).unwrap()).collect::<BTreeSet<_>>().contains(&commit(*e))))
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
        s.keys.push(ForkKey { supersedes: t.current(), seals: (0..3).filter(|p| !Self::out(&reading, usize::from(*p))).collect(), basis, end, history: self.carried(n, &rests, rule) });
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
    let first = ForkKey { supersedes: BTreeSet::new(), seals: BTreeSet::from([0, 1, 2]), basis: Vec::new(), end: None, history: BTreeSet::new() };
    let holds = || (BTreeSet::from([0]), BTreeSet::new());
    walk(Fork { keys: vec![first], holds: [holds(), holds(), holds()], side: 0, writes: BTreeSet::new() }, |s| s.step(rule))
}

// spec/keys.md §14, §7 (FK_rule, FKC_any, FKC_carryall, FKC_carrycounts): through a fork and its
// end nobody opens a write made where it is revoked, the sides do not rotate against each other, and
// what the third party wrote on the losing side is read after
#[test]
fn a_fork_keeps_its_sides_keys_apart() {
    let walked = fork(ForkRule::Built);
    assert!(walked.is_ok_and(|n| n > 1000), "{walked:?}");
    assert_eq!(fork(ForkRule::AllCount), Err("Bounded"));
    assert_eq!(fork(ForkRule::CarryAll), Err("NoOpen"));
    assert_eq!(fork(ForkRule::CarryCounting), Err("EndKeeps"));
}

// ---- a hostile writer ----

/// A thing that W writes until it is revoked, and honest node 1. Everyone sees everything.
#[derive(Clone, PartialEq, Eq, Hash, Default)]
struct Hostile {
    /// Per key: what it supersedes, whom it is sealed to.
    keys: Vec<(BTreeSet<KeyId>, BTreeSet<u8>)>,
    revoked: bool,
    signed: usize,
    rotated: usize,
}

const HONEST: u8 = 1;
const W: u8 = 9;

impl Hostile {
    fn readers(&self) -> Readers {
        [HONEST, W].into_iter().filter(|a| *a != W || !self.revoked).map(|a| (act(a), 0)).collect()
    }
    fn thing(&self) -> ThingKeys {
        let mut t = ThingKeys::default();
        for (i, (supersedes, seals)) in (0u8..).zip(&self.keys) {
            t.records.insert(key(i), record(1, i));
            t.superseded.extend(supersedes);
            t.seals.insert(key(i), seals.iter().map(|a| (act(*a), aids(&[*a]))).collect());
        }
        t
    }
    fn opens(&self, who: u8, k: &KeyId) -> bool {
        self.keys[usize::from(k.0[0])].1.contains(&who)
    }
    fn made(&self) -> Hostile {
        let p = plan(&self.thing(), &self.readers(), &plain_actors(&[HONEST, W]), false);
        let mut s = self.clone();
        s.keys.push((p.supersedes, p.seals.iter().map(|(a, _)| who(a)).collect()));
        s.rotated += 1;
        s
    }
    /// `last`: the honest one rotates only once it opens no current key.
    fn step(&self, most: usize, last: bool) -> Result<Vec<Hostile>, &'static str> {
        let t = self.thing();
        let current = t.current();
        let some = current.iter().any(|k| self.opens(HONEST, k));
        let due = due(&t, &Grants { readers: &self.readers(), rotator_reads: &|_| true }, &plain_actors(&[HONEST, W]), Some(&|k| self.opens(HONEST, k) || last && some)).is_some();
        if !due && !current.iter().all(|k| self.opens(HONEST, k)) {
            return Err("Live");
        }
        if !due && self.revoked && current.iter().any(|k| self.opens(W, k)) {
            return Err("Heal");
        }
        if self.rotated > self.signed + 1 {
            return Err("Work");
        }
        let mut next: Vec<Hostile> = due.then(|| self.made()).into_iter().collect();
        if !self.revoked {
            next.push(Hostile { revoked: true, ..self.clone() }.made());
            for seals in [aid_set(&[W]), aid_set(&[W, HONEST])].into_iter().filter(|_| self.signed < most) {
                for supersedes in [BTreeSet::new(), current.clone()] {
                    let mut s = self.clone();
                    s.keys.push((supersedes, seals.clone()));
                    s.signed += 1;
                    next.push(s);
                }
            }
        }
        Ok(next)
    }
}

fn aid_set(a: &[u8]) -> BTreeSet<u8> {
    a.iter().copied().collect()
}

// spec/keys.md §4 Due: a hostile writer's records lock nobody out for longer than the next honest rotation, cost one each,
// and its revoke heals; not so where a writer rotates only once it opens no current key at all
#[test]
fn a_hostile_writers_keys_heal() {
    let hostile = |last| walk(Hostile { keys: vec![(BTreeSet::new(), aid_set(&[HONEST, W]))], ..Hostile::default() }, |s| s.step(3, last));
    let walked = hostile(false);
    assert!(walked.is_ok_and(|n| n > 50), "{walked:?}");
    assert_eq!(hostile(true), Err("Live"));
}

// ---- what an actor of forked keys reads ----

/// The forked actor, which one writer of the thing goes by on the side of KA and another on that of KB; K0 came before.
const M: u8 = 100;
const K0: u8 = 200;
const KA: u8 = 201;
const KB: u8 = 202;

/// A role commit on the thing: a key with its seals, or one seal added at a key.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
struct Put {
    /// The key, its `n`, its writer and what it supersedes.
    made: Option<(KeyId, u64, usize, BTreeSet<KeyId>)>,
    seals: BTreeSet<(KeyId, u8)>,
}

/// What each holds, and the seals a hostile writer added.
type Sides = ([BTreeSet<Put>; 2], usize);

struct Over {
    /// Whether the second never holds the first's succession.
    unheard: bool,
    /// How many seals a writer valid on both sides adds for M, at any key, sealed to any key of M.
    junk: usize,
    /// A key sealed to a rival's keys that the node does not go by counts as any that was replaced.
    all_count: bool,
}

impl Over {
    fn actors(&self, n: usize) -> Actors {
        let (mine, theirs) = if n == 0 { (KA, KB) } else { (KB, KA) };
        let rivals = [by_admin(KA, &[K0]), by_admin(KB, &[K0])];
        let view = match n {
            _ if self.all_count => view(K0, &[by_admin(theirs, &[K0]), by_admin(mine, &[theirs])], &[]),
            1 if self.unheard => view(K0, &rivals[1..], &[]),
            _ => view(K0, &rivals, &[theirs]),
        };
        Actors::from([(act(M), view)])
    }
    fn thing(&self, n: usize, held: &BTreeSet<Put>) -> ThingKeys {
        let said = |p: &Put| Said {
            supersedes: p.made.iter().flat_map(|m| &m.3).copied().collect(),
            records: p.made.iter().map(|(k, n, _, _)| (*k, record(*n, 0))).collect(),
            seals: p.seals.iter().map(|(k, to)| SealOf { key: *k, to: (act(M), aids(&[*to])), untrue: false }).collect(),
            ..Said::default()
        };
        ThingKeys::of(&held.iter().map(said).collect::<Vec<_>>(), &self.actors(n))
    }
    fn step(&self, n: usize, held: &BTreeSet<Put>) -> Option<BTreeSet<Put>> {
        let (t, actors, readers) = (self.thing(n, held), self.actors(n), Readers::from([(act(M), 0)]));
        let why = due(&t, &Grants { readers: &readers, rotator_reads: &|_| true }, &actors, None);
        // what is sealed to a key it never hears of is due after the pass
        let put = if why.is_some() {
            let p = plan(&t, &readers, &actors, false);
            let id = KeyId(osis_base::hash::hash(format!("{} {n} {:?}", p.n, p.supersedes).as_bytes()));
            Put { made: Some((id, p.n, n, p.supersedes)), seals: p.seals.into_iter().flat_map(|(_, to)| to).map(|k| (id, number(&k))).collect() }
        } else {
            let seals: BTreeSet<_> = missing(&t, &readers, &actors, |_| true).into_iter().flat_map(|s| s.to.into_iter().map(move |k| (s.key, number(&k)))).collect();
            (!seals.is_empty()).then_some(Put { made: None, seals })?
        };
        Some(held.iter().cloned().chain([put]).collect())
    }
    fn next(&self, (held, junk): &Sides) -> Result<Vec<Sides>, &'static str> {
        let both: BTreeSet<Put> = held[0].union(&held[1]).cloned().collect();
        if both.iter().filter(|p| p.made.is_some()).count() >= 7 + 3 * junk {
            return Err("Bounded");
        }
        // no key made on a side is sealed to what that side replaced
        let revoked = |by: usize| [K0, if by == 0 { KB } else { KA }];
        if both.iter().any(|p| p.made.as_ref().is_some_and(|m| m.2 < 2 && p.seals.iter().any(|(_, to)| revoked(m.2).contains(to)))) {
            return Err("NoOpen");
        }
        let mut next: Vec<Sides> = Vec::new();
        for n in 0..2 {
            if let Some(h) = self.step(n, &held[n]) {
                let mut t = held.clone();
                t[n] = h;
                next.push((t, *junk));
            }
        }
        let rests = next.is_empty();
        if *junk < self.junk {
            for p in both.iter().filter(|p| p.made.is_some()) {
                for m in [K0, KA, KB] {
                    let put = Put { made: None, seals: BTreeSet::from([(p.made.as_ref().unwrap().0, m)]) };
                    next.push((held.clone().map(|h| h.into_iter().chain([put.clone(), p.clone()]).collect()), junk + 1));
                }
            }
        }
        if held[0] != held[1] {
            next.push(([both.clone(), both], *junk));
        } else if rests {
            for (n, held) in held.iter().enumerate() {
                let t = self.thing(n, held);
                if t.current().is_empty() || !t.current().iter().all(|k| t.sealed(k, &act(M))) {
                    return Err("Rest");
                }
            }
        }
        Ok(next)
    }
    fn walk(&self) -> Result<usize, &'static str> {
        let first = BTreeSet::from([Put { made: Some((key(1), 1, 9, BTreeSet::new())), seals: BTreeSet::from([(key(1), K0)]) }]);
        walk(([first.clone(), first], 0), |s| self.next(s))
    }
}

// spec/keys.md §14: what an actor of forked keys reads comes to rest with a key of its own on each side, sealed to nothing
// that side replaced; also where a writer valid on both adds seals to either. Where every such key counts, the sides rotate
// against each other without end
#[test]
fn what_an_actor_of_forked_keys_reads_has_keys_per_side() {
    for junk in [0, 2] {
        let over = |all_count| Over { unheard: false, junk, all_count }.walk();
        let built = over(false);
        assert!(built.is_ok_and(|n| n > 2), "{junk}: {built:?}");
        assert_eq!(over(true), Err("Bounded"), "{junk}");
    }
    // one never hears of the other's succession: what is sealed to its keys is due after every pass, and rests too
    assert!(Over { unheard: true, junk: 0, all_count: false }.walk().is_ok());
}
