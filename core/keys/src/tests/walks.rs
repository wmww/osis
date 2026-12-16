//! core/test/tla/keys/KeyRot.tla's worlds walked whole over the rules themselves: every order in which
//! the nodes writing a few things rotate, re-seal and sync after one party's removal. Each broken
//! variant of a rule must be caught by the invariant the model names for it.

use super::{commit, key, person, thing, tid};
use crate::{Me, Readers, Record, Roster, Seal, ThingKeys, World, due, missing, plan};
use osis_base::{Actor, KeyId, Tid};
use osis_schema::core_types::KemKey;
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Rule {
    /// The rule as built.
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

/// Things 1.. in order; `reads`: (actor, thing); `writers`: (node, the thing it writes), each node a
/// person holding write there; `on`: the thing P reads until it is removed.
#[derive(Clone)]
struct Case {
    things: u8,
    reads: Vec<(u8, u8)>,
    writers: Vec<u8>,
    on: u8,
    by_itself: bool,
    /// Rotations made for no reason.
    spurious: u8,
    most: usize,
    rule: Rule,
}

const P: Actor = Actor::Key(osis_base::KeyActorId([99; 32]));

/// A role commit: a key of `x`, or boxes added there; the removal of P with the first or alone.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Commit {
    x: u8,
    made: Option<(u64, BTreeSet<KeyId>)>,
    boxes: Vec<Seal>,
    removes: bool,
    /// Its basis, whole: the commits of `x` its writer held.
    held: u32,
    /// Made by a writer that held the removal, or over an actor's key so made.
    safe: bool,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct State {
    commits: Vec<Commit>,
    knows: Vec<u32>,
    removed: bool,
    spurious: u8,
}

impl Case {
    fn readers(&self, x: u8, knows_removal: bool) -> Readers {
        let mut r: Readers = self.reads.iter().filter(|e| e.1 == x).map(|e| (thing(e.0), 0)).collect();
        r.extend((0u8..).zip(&self.writers).filter(|w| *w.1 == x).map(|w| (person(w.0), 0)));
        if x == self.on && !knows_removal {
            r.insert(P, 0);
        }
        r
    }
    fn world(&self, s: &State, knows: u32) -> World {
        let mut w = World::new();
        for (i, c) in s.commits.iter().enumerate().filter(|(i, _)| knows & (1 << i) != 0) {
            let t: &mut ThingKeys = w.entry(tid(c.x)).or_default();
            if let Some((n, supersedes)) = &c.made {
                t.records.insert(key(i as u8), Record { n: *n, floor: 0, supersedes: supersedes.clone(), kem: KemKey::X25519MlKem768(Vec::new()), commit: commit(i as u8) });
            }
            for b in &c.boxes {
                t.boxes.entry(b.key).or_default().insert((b.actor, b.to.clone()));
            }
        }
        w
    }
    /// The keys `who` opens by the boxes of the commits `knows`.
    fn opens(&self, s: &State, knows: u32, who: &Actor) -> BTreeSet<KeyId> {
        let mut open = BTreeSet::new();
        loop {
            let before = open.len();
            for (_, c) in s.commits.iter().enumerate().filter(|(i, _)| knows & (1 << i) != 0) {
                for b in &c.boxes {
                    if b.actor == *who || !b.to.is_empty() && b.to.is_subset(&open) {
                        open.insert(b.key);
                    }
                }
            }
            if open.len() == before {
                return open;
            }
        }
    }
    fn removal(s: &State, knows: u32) -> Option<usize> {
        s.commits.iter().enumerate().position(|(i, c)| c.removes && knows & (1 << i) != 0)
    }

    /// What rotating `x` would box, under the case's rule.
    fn planned(&self, w: &World, x: u8, knows_removal: bool) -> Vec<Vec<(Actor, BTreeSet<KeyId>)>> {
        let readers = self.readers(x, knows_removal);
        let mut boxes = plan(w, &tid(x), &readers, false).boxes;
        for a in readers.keys() {
            let Some(m) = a.thing().filter(|_| !boxes.iter().any(|b| b.0 == *a)) else { continue };
            let current = w[&m].current();
            let one_back = |k: &KeyId| w[&m].boxes[k].iter().any(|(a, _)| *a == thing(x));
            if self.rule == Rule::Naive || self.rule == Rule::OneDeep && !current.iter().any(one_back) {
                boxes.push((*a, current));
            }
        }
        let mut out = vec![boxes];
        if self.rule == Rule::Single {
            for i in 0..out[0].len() {
                out = out.into_iter().flat_map(|b| b[i].1.iter().map(|k| { let mut c = b.clone(); c[i].1 = BTreeSet::from([*k]); c }).collect::<Vec<_>>().into_iter().chain(b[i].1.is_empty().then(|| b.clone())).collect::<Vec<_>>()).collect();
            }
        }
        out
    }
    fn rotate(&self, s: &State, node: usize, removes: bool) -> Vec<State> {
        let (x, knows) = (self.writers[node], s.knows[node]);
        let w = self.world(s, knows);
        let gone = removes || Self::removal(s, knows).is_some();
        let p = plan(&w, &tid(x), &self.readers(x, gone), false);
        let safe = x == self.on && gone || self.reads.iter().filter(|e| e.1 == x).any(|e| w[&tid(e.0)].current().iter().any(|k| s.commits[k.0[0] as usize].safe));
        let id = key(s.commits.len() as u8);
        let held = (0..s.commits.len()).filter(|i| knows & (1 << i) != 0 && s.commits[*i].x == x).fold(0, |m, i| m | 1 << i);
        self.planned(&w, x, gone).into_iter().map(|boxes| {
            let boxes = boxes.into_iter().map(|(actor, to)| Seal { key: id, actor, to }).collect();
            s.with(node, Commit { x, made: Some((p.n, p.supersedes.clone())), boxes, removes, held, safe })
        }).collect()
    }
    /// Whether a rotation is due at `node`, and the boxes it owes.
    fn duties(&self, s: &State, node: usize) -> (bool, Vec<Seal>) {
        let (x, knows) = (self.writers[node], s.knows[node]);
        let w = self.world(s, knows);
        let removal = Self::removal(s, knows).filter(|_| x == self.on);
        let readers = self.readers(x, removal.is_some());
        let ended: Vec<_> = removal.map(|i| (P, commit(i as u8))).into_iter().collect();
        let reaches = |a: &osis_base::CommitId, b: &osis_base::CommitId| a == b || s.commits[a.0[0] as usize].held & (1 << b.0[0]) != 0;
        let roster = Roster { thing: &tid(x), readers: &readers, ended: &ended, reaches: &reaches };
        let mine = self.opens(s, knows, &person(node as u8));
        let me = Me { through: &BTreeSet::from([person(node as u8)]), opens: &|k| mine.contains(k) };
        let idle = self.rule == Rule::Lazy && self.reads.iter().any(|e| e.0 == x);
        (!idle && due(&w, &roster, Some(me)).is_some(), missing(&w, &roster, |k| mine.contains(k)))
    }

    /// Walks every order; the invariant broken first, or how many states there are.
    fn walk(&self) -> Result<usize, &'static str> {
        let mut first = State { commits: Vec::new(), knows: vec![(1 << self.things) - 1; self.writers.len()], removed: false, spurious: 0 };
        for x in 1..=self.things {
            let boxes = self.readers(x, false).into_keys().map(|actor| Seal { key: key(x - 1), actor, to: actor.thing().map(|t| key(t.as_bytes()[0] - 1)).into_iter().collect() }).collect();
            first.commits.push(Commit { x, made: Some((1, BTreeSet::new())), boxes, removes: false, held: 0, safe: false });
        }
        let (mut seen, mut go) = (HashSet::from([first.clone()]), vec![first]);
        while let Some(s) = go.pop() {
            let all = (1u32 << s.commits.len()) - 1;
            let p = self.opens(&s, all, &P);
            if s.commits.iter().enumerate().any(|(i, c)| c.made.is_some() && c.safe && p.contains(&key(i as u8))) {
                return Err("NoRegress");
            }
            if (1..=self.things).any(|x| s.commits.iter().filter(|c| c.x == x && c.made.is_some()).count() >= self.most) {
                return Err("Bounded");
            }
            let duties: Vec<_> = (0..self.writers.len()).map(|n| self.duties(&s, n)).collect();
            if s.removed && s.knows.iter().all(|k| *k == all) && duties.iter().all(|d| !d.0 && d.1.is_empty()) {
                let w = self.world(&s, all);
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
            let mut next = Vec::new();
            for (n, (due, owed)) in duties.into_iter().enumerate() {
                if due {
                    next.extend(self.rotate(&s, n, false));
                }
                if s.spurious < self.spurious {
                    next.extend(self.rotate(&s, n, false).into_iter().map(|t| State { spurious: s.spurious + 1, ..t }));
                }
                if !owed.is_empty() {
                    next.push(s.with(n, Commit { x: self.writers[n], made: None, boxes: owed, removes: false, held: 0, safe: false }));
                }
                if !s.removed && self.writers[n] == self.on {
                    let removed = if self.by_itself { vec![s.with(n, Commit { x: self.on, made: None, boxes: Vec::new(), removes: true, held: 0, safe: false })] } else { self.rotate(&s, n, true) };
                    next.extend(removed.into_iter().map(|t| State { removed: true, ..t }));
                }
                for m in n + 1..self.writers.len() {
                    let both = s.knows[n] | s.knows[m];
                    let mut t = s.clone();
                    (t.knows[n], t.knows[m]) = (both, both);
                    next.push(t);
                }
            }
            for t in next {
                if seen.insert(t.clone()) {
                    go.push(t);
                }
            }
        }
        Ok(seen.len())
    }
}

impl State {
    fn with(&self, node: usize, c: Commit) -> State {
        let mut s = self.clone();
        s.knows[node] |= 1 << s.commits.len();
        s.commits.push(c);
        s
    }
}

/// P reads 1, 1 reads 2, 2 reads 3.
fn chain() -> Case {
    Case { things: 3, reads: vec![(1, 2), (2, 3)], writers: vec![1, 2, 3], on: 1, by_itself: false, spurious: 0, most: 5, rule: Rule::Built }
}
/// P reads 1, which two nodes write and 2 reads nothing but; 1 reads 2.
fn two_writers() -> Case {
    Case { things: 2, reads: vec![(1, 2)], writers: vec![1, 1, 2], spurious: 1, most: 6, ..chain() }
}
/// 1 and 2 read each other; P reads 2.
fn ring() -> Case {
    Case { things: 2, reads: vec![(1, 2), (2, 1)], writers: vec![1, 2], on: 2, ..chain() }
}
/// 1 reads 2, 2 reads 3, 3 reads 1; P reads 2.
fn ring_of_three() -> Case {
    Case { things: 3, reads: vec![(1, 2), (2, 3), (3, 1)], on: 2, ..chain() }
}

// spec/keys.md, Properties: at rest the removed party opens no current key, every reading actor is boxed
// at each, and no thing rotates without end (KeyRot: KR_chain, KR_chain_self, KR_conc, KR_cycle,
// KR_cycle_self, KR_cycle3)
#[test]
fn a_removal_settles_and_shuts_the_party_out() {
    for (name, case) in [
        ("chain", chain()),
        ("chain, by itself", Case { by_itself: true, ..chain() }),
        ("two writers", two_writers()),
        ("ring", ring()),
        ("ring, by itself", Case { by_itself: true, ..ring() }),
        ("ring of three", ring_of_three()),
    ] {
        let walked = case.walk();
        assert!(walked.is_ok_and(|n| n > 10), "{name}: {walked:?}");
    }
}

// the same walks catch each rule weakened (KeyRot: KRC_chain_lazy, KRC_conc_single, KRC_cycle_naive,
// KRC_cycle3_one)
#[test]
fn a_weaker_rule_fails() {
    let with = |rule, case: Case| Case { rule, ..case }.walk();
    assert_eq!(with(Rule::Lazy, chain()), Err("Excluded"));
    assert_eq!(with(Rule::Single, two_writers()), Err("NoRegress"));
    assert!(matches!(with(Rule::Naive, ring()), Err("NoRegress" | "Bounded")));
    assert!(matches!(with(Rule::OneDeep, ring_of_three()), Err("NoRegress" | "Bounded")));
}
