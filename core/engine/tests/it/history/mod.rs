//! Histories written in the model's acts, and what must hold of every node given one
//! (notes/test-design.md, History tests). Three writers act on one thing: `A`, who made it,
//! and `B` and `C`, who may write it.
//!
//! - `play` makes the history's commits on the writers' own nodes. Each writer has the others'
//!   commits as soon as they are made, unless `apart` holds it away until `meet`. A step that is
//!   refused, or writes nothing, fails the test.
//! - `check` gives the commits to a reader in each way a node may come by them (`Way`), compares
//!   what each shows with a node that keeps every body, and runs the test's claim on every one.
//!
//! Nothing here names a unit, a key or an engine's inside. A written value is the name of its
//! write: `A.purges("one")` purges the write of "one".
#![allow(dead_code)] // the acts are the model's, whether or not a test plays each yet

mod node;
mod pairs;
mod removals;
mod rules;

use crate::common::*;
use osis_base::{Ak, CommitId, PurgeBy, Role, Strong, Tid, Time, Value};
use osis_commit::PurgeItem;
use osis_crdt::{Op, PathOp, PathSeg};
use osis_engine::flows::Lowering;
use osis_engine::local_peer::{LocalPeer, Package, Peer};
use osis_engine::{Error, Mutation};
use osis_schema::{Aspect, History};
use osis_schema::core_types::{self as ct, RetentionEntry, RetentionSetting};
use std::collections::{BTreeMap, BTreeSet};

pub use Who::*;
pub use node::check;

pub const MINUTE: u64 = 60_000;
pub const HOUR: u64 = 60 * MINUTE;
pub const DAY: u64 = 24 * HOUR;

/// The thing every history starts with.
pub const THING: &str = "the thing";

const REGISTER: &str = "t:reg.0";
const TAG_SET: &str = "t:tags.0";
const ITEMS: &str = "t:map.0";
const WORDS: &str = "t:text.0";
const SIGNAL: &str = "t:sig~0";

/// The aspects written by their schema, as an app does.
const TYPED: [&Aspect<Value>; 4] = [&REG, &TAGS, &MAP, &TEXT];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Who {
    A,
    B,
    C,
}

/// One act, with what it says of itself. Plain unless a method below adds to it.
#[derive(Clone, Debug)]
pub struct Step {
    by: Who,
    what: What,
    on: String,
    expires: Option<u64>,
    on_replace: bool,
    purge_by: Option<PurgeBy>,
}

#[derive(Clone, Debug)]
enum What {
    /// One commit of these writes, each with the thing it is on (`None`: the step's) and the value that names it.
    Write(Vec<Part>),
    Mint,
    Grant(Who, Role),
    Remove(Who),
    Lower(Who, Role),
    Keep(RetentionEntry),
    Purge(String),
    PurgeAspect,
    Destroy,
    Undo(String),
    Snapshot,
    Wait(u64),
    Ahead(u64),
    Apart,
    Meet,
}

#[derive(Clone, Debug)]
struct Part {
    on: Option<String>,
    aspect: &'static str,
    name: Option<String>,
    op: PathOp,
}

/// Time passes.
pub fn wait(ms: u64) -> Step {
    A.step(What::Wait(ms))
}

/// `who` is offline: it gives nothing and takes nothing until `meet`.
pub fn apart(who: Who) -> Step {
    who.step(What::Apart)
}

/// Everyone is online again, and has every commit.
pub fn meet() -> Step {
    A.step(What::Meet)
}

fn key(k: &str) -> PathSeg {
    PathSeg::Key(s(k))
}

impl Who {
    fn step(self, what: What) -> Step {
        Step { by: self, what, on: THING.into(), expires: None, on_replace: false, purge_by: None }
    }

    fn write(self, aspect: &'static str, name: Option<&str>, path: Vec<PathSeg>, op: Op) -> Step {
        self.step(What::Write(vec![Part { on: None, aspect, name: name.map(Into::into), op: PathOp { path, op } }]))
    }

    /// Sets the register: each value replaces the one before.
    pub fn sets(self, v: &str) -> Step {
        self.write(REGISTER, Some(v), vec![], Op::Set(s(v)))
    }

    /// Adds `v` to the set.
    pub fn adds(self, v: &str) -> Step {
        self.write(TAG_SET, Some(v), vec![], Op::Add(s(v)))
    }

    /// Removes `v` from the set.
    pub fn drops(self, v: &str) -> Step {
        self.write(TAG_SET, None, vec![], Op::Remove(s(v)))
    }

    /// Puts an entry `k`, named `v`, in the map of items.
    pub fn puts(self, k: &str, v: &str) -> Step {
        self.write(ITEMS, Some(v), vec![key(k)], Op::Set(item(v, 1)))
    }

    /// Writes inside entry `k` of the map of items, whoever put it.
    pub fn counts(self, k: &str, n: i64) -> Step {
        self.write(ITEMS, None, vec![key(k), PathSeg::Field(1)], Op::Set(Value::Int(n)))
    }

    /// Removes entry `k` of the map of items.
    pub fn takes_out(self, k: &str) -> Step {
        self.write(ITEMS, None, vec![], Op::Remove(s(k)))
    }

    /// Types `v` into the text at `at`.
    pub fn types(self, at: usize, v: &str) -> Step {
        self.write(WORDS, Some(v), vec![], Op::Insert { at, items: vec![s(v)] })
    }

    /// Deletes `len` characters of the text at `at`.
    pub fn deletes(self, at: usize, len: usize) -> Step {
        self.write(WORDS, None, vec![], Op::Delete { at, len })
    }

    /// This writer's clock runs `ms` ahead of the others' from now on.
    pub fn ahead(self, ms: u64) -> Step {
        self.step(What::Ahead(ms))
    }

    /// Fires the signal.
    pub fn fires(self, v: &str) -> Step {
        self.write(SIGNAL, Some(v), vec![], Op::Set(s(v)))
    }

    /// Makes a thing under `THING` (`on`: under another), named `t`, held by it.
    pub fn mints(self, t: &str) -> Step {
        let mut x = self.step(What::Mint);
        x.on = t.into();
        x
    }

    pub fn grants(self, to: Who, role: Role) -> Step {
        self.step(What::Grant(to, role))
    }

    /// Takes `who`'s role away, keeping what this writer has seen of its writes.
    pub fn removes(self, who: Who) -> Step {
        self.step(What::Remove(who))
    }

    /// Lowers `who` to `role`, as `removes`.
    pub fn lowers(self, who: Who, role: Role) -> Step {
        self.step(What::Lower(who, role))
    }

    /// Sets the thing's history: every aspect's replaced writes are kept for `ms` (`u64::MAX`: for good,
    /// 0: not at all).
    pub fn keeps(self, ms: u64) -> Step {
        let history = match ms {
            0 => None,
            u64::MAX => Some(History::Forever),
            _ => Some(History::AfterReplaced(ms)),
        };
        self.step(What::Keep(RetentionEntry { history, ..Default::default() }))
    }

    /// Sets the thing to purge what is replaced.
    pub fn keeps_nothing_replaced(self) -> Step {
        self.step(What::Keep(RetentionEntry::PURGE_ON_REPLACE))
    }

    /// Purges the write of `v`.
    pub fn purges(self, v: &str) -> Step {
        self.step(What::Purge(v.into()))
    }

    /// Purges the register whole.
    pub fn purges_the_register(self) -> Step {
        self.step(What::PurgeAspect)
    }

    /// Destroys thing `t`.
    pub fn destroys(self, t: &str) -> Step {
        let mut x = self.step(What::Destroy);
        x.on = t.into();
        x
    }

    /// Undoes the commit that wrote `v`.
    pub fn undoes(self, v: &str) -> Step {
        self.step(What::Undo(v.into()))
    }

    /// Compacts: a snapshot of each aspect of the thing holding content.
    pub fn snapshots(self) -> Step {
        self.step(What::Snapshot)
    }
}

impl Step {
    /// On thing `t`, not `THING`.
    pub fn on(mut self, t: &str) -> Step {
        self.on = t.into();
        self
    }

    /// The writes of `other` in the same commit.
    pub fn with(mut self, other: Step) -> Step {
        let (What::Write(mine), What::Write(more)) = (&mut self.what, other.what) else { panic!("only writes share a commit") };
        mine.extend(more.into_iter().map(|p| Part { on: p.on.or(Some(other.on.clone())), ..p }));
        self
    }

    /// Expires `ms` after it is made.
    pub fn expiring(mut self, ms: u64) -> Step {
        self.expires = Some(ms);
        self
    }

    /// Purged once it is replaced, whatever the setting says.
    pub fn purged_on_replace(mut self) -> Step {
        self.on_replace = true;
        self
    }

    pub fn purgeable_by(mut self, who: PurgeBy) -> Step {
        self.purge_by = Some(who);
        self
    }
}

/// A commit as its writer made it.
#[derive(Clone)]
struct Made {
    pack: Package,
    by: Who,
    at: Time,
}

/// A written value: the commit and the aspect.
#[derive(Clone)]
struct Named {
    commit: CommitId,
    on: (Tid, Ak),
    /// When it is gone by its own expiry.
    expires: Option<Time>,
    /// Purged once it is replaced.
    on_replace: bool,
    /// The commits purging it.
    purges: Vec<CommitId>,
}

/// A history played: its commits in the order made, and what the harness knows of them.
pub struct Played {
    made: Vec<Made>,
    things: BTreeMap<String, Tid>,
    people: BTreeMap<Who, Tid>,
    values: BTreeMap<String, Named>,
    /// The commits undoing another: what one writes back is a write of its own.
    undos: BTreeSet<CommitId>,
    now: Time,
    /// A reader of the thing, holding what it held before the history.
    reader: std::cell::RefCell<Peer>,
    /// `A`'s own node at the end.
    writer: std::cell::RefCell<Option<Peer>>,
    /// The steps refused where the history allowed it (`play_allowing`).
    pub refused: Vec<String>,
}

struct Stage {
    lp: LocalPeer,
    thing: Tid,
}

/// The three writers and the reader before any history: built once per test process.
fn stage() -> (Stage, Peer) {
    let (mut lp, thing) = LocalPeer::cached("history::stage", || {
        let mut lp = net(3, 0);
        let people: Vec<Tid> = lp.peers.iter().map(|p| p.engine.tid()).collect();
        let a = &mut lp.peers[0].engine;
        let mut m = Mutation::new();
        let t = a.new_actor_in(&mut m, people[0]);
        a.commit(m).unwrap();
        lp.hold(t);
        for w in &people[1..] {
            lp.peers[0].engine.grant(&t, w, &grant(Role::Write)).unwrap();
        }
        let mut r = Peer::new(3, T0).unwrap();
        lp.meet(0, &mut r).unwrap();
        lp.peers[0].engine.grant(&t, &r.engine.tid(), &grant(Role::Read)).unwrap();
        lp.sync_all().unwrap();
        r.engine.hold(Strong(t)).unwrap();
        let link = lp.peers[0].engine.locator(&t, Vec::new()).unwrap().unwrap();
        r.engine.follow_locator(&link).unwrap();
        let mut before: Vec<_> = lp.peers[0].engine.commit_ids().into_iter().map(|c| (lp.peers[0].engine.header(&c).unwrap().ts, c)).collect();
        before.sort();
        for (_, c) in before {
            let pk = lp.peers[0].engine.package(&c).unwrap().unwrap();
            r.receive(&pk.bytes, pk.blobs).unwrap();
        }
        assert!(r.engine.closure_holds(&t), "the reader holds the thing");
        lp.peers.push(r);
        lp.advance(1_000);
        (lp, t)
    });
    let reader = lp.peers.pop().unwrap();
    (Stage { lp, thing }, reader)
}

/// Plays a history; a step refused or writing nothing fails the test.
pub fn play(steps: &[Step]) -> Played {
    let p = play_allowing(steps);
    assert!(p.refused.is_empty(), "refused: {:#?}", p.refused);
    p
}

/// `play`, naming the steps refused (`Played::refused`) instead of failing.
pub fn play_allowing(steps: &[Step]) -> Played {
    let (Stage { lp, thing }, reader) = stage();
    // what `check` looks through at `A`'s node
    node::record(&lp.peers[0]);
    let people = [A, B, C].into_iter().zip(&lp.peers).map(|(w, p)| (w, p.engine.tid())).collect();
    let seen = lp.peers.iter().flat_map(|p| p.engine.commit_ids()).collect();
    let mut run = Run {
        seen,
        given: vec![BTreeSet::new(); lp.peers.len()],
        apart: BTreeSet::new(),
        lp,
        p: Played { made: Vec::new(), things: [(THING.to_string(), thing)].into(), people, values: BTreeMap::new(), undos: BTreeSet::new(), now: T0, reader: reader.into(), writer: None.into(), refused: Vec::new() },
    };
    for x in steps {
        // a step on a write that was refused is refused with it
        if let What::Purge(v) | What::Undo(v) = &x.what
            && !run.p.values.contains_key(v)
        {
            assert!(!run.p.refused.is_empty(), "nothing wrote {v:?}");
            run.p.refused.push(format!("{x:?}: its write was refused"));
            continue;
        }
        match run.act(x) {
            Ok(wrote) => assert!(wrote, "{x:?}: wrote nothing"),
            Err(e) => run.p.refused.push(format!("{x:?}: {e}")),
        }
        run.spread();
        run.lp.advance(1_000);
    }
    assert!(run.apart.is_empty(), "the history ends with {:?} apart", run.apart);
    run.p.now = run.lp.peers[0].engine.wall();
    *run.p.writer.borrow_mut() = Some(run.lp.peers.swap_remove(0));
    run.p
}

struct Run {
    lp: LocalPeer,
    p: Played,
    /// Every commit noted, or held before the history.
    seen: BTreeSet<CommitId>,
    /// The commits of `Played::made` each writer was given, by index.
    given: Vec<BTreeSet<usize>>,
    apart: BTreeSet<Who>,
}

impl Run {
    /// Does one step; whether it did anything.
    fn act(&mut self, x: &Step) -> Result<bool, Error> {
        let i = x.by as usize;
        if let What::Mint = x.what {
            let e = &mut self.lp.peers[i].engine;
            let mut m = Mutation::new();
            let t = e.new_thing(&mut m, self.p.things[THING]);
            self.p.things.insert(x.on.clone(), t);
            return Ok(e.commit(m)?.is_some());
        }
        let t = *self.p.things.get(&x.on).unwrap_or_else(|| panic!("no thing {:?}", x.on));
        let e = &mut self.lp.peers[i].engine;
        let now = e.wall();
        Ok(match &x.what {
            What::Mint => unreachable!("above"),
            What::Write(parts) => {
                let mut m = Mutation::new();
                let expires = x.expires.map(|ms| Time(now.0 + ms));
                let mut names = Vec::new();
                for p in parts {
                    let (t, a) = (p.on.as_ref().map_or(t, |n| self.p.things[n]), ak(p.aspect));
                    match TYPED.into_iter().find(|k| k.name() == a) {
                        Some(k) => m.op(t, k, p.op.clone())?,
                        None => m.op(t, &a, p.op.clone())?,
                    };
                    if let Some(at) = expires {
                        m.expires(t, &a, at)?;
                    }
                    if x.on_replace {
                        m.purge_on_replace(t, &a, true)?;
                    }
                    if let Some(by) = x.purge_by {
                        m.purge_by(t, &a, by)?;
                    }
                    names.extend(p.name.clone().map(|n| (n, (t, a))));
                }
                let Some(commit) = e.commit(m)? else { return Ok(false) };
                for (n, on) in names {
                    let was = self.p.values.insert(n.clone(), Named { commit, on, expires, on_replace: x.on_replace, purges: Vec::new() });
                    assert!(was.is_none(), "{n:?} names two writes");
                }
                true
            }
            What::Grant(to, role) => !e.grant(&t, &self.p.people[to], &grant(*role))?.commits.is_empty(),
            What::Remove(who) => !e.lower(&t, &Lowering { holder: self.p.people[who], new: None, retain: None })?.commits.is_empty(),
            What::Lower(who, role) => !e.lower(&t, &Lowering { holder: self.p.people[who], new: Some(grant(*role)), retain: None })?.commits.is_empty(),
            What::Keep(entry) => {
                let mut m = Mutation::new();
                m.set(t, &ct::RETENTION, &RetentionSetting { default: Some(*entry), ..Default::default() })?;
                e.commit(m)?.is_some()
            }
            What::Purge(v) => {
                let n = self.p.values[v].clone();
                let mut m = Mutation::new();
                m.purge_commit(n.commit, n.on.0, n.on.1);
                self.purge(i, t, m, |name, _| name == v)? && !self.p.values[v].purges.is_empty()
            }
            What::PurgeAspect => {
                let mut m = Mutation::new();
                m.purge(PurgeItem::Aspect { tid: t, ak: ak(REGISTER) });
                self.purge(i, t, m, |_, n| n.on == (t, ak(REGISTER)))?
            }
            What::Destroy => {
                let mut m = Mutation::new();
                m.purge(PurgeItem::Aspect { tid: t, ak: ct::CREATED.name() });
                self.purge(i, t, m, |_, n| n.on.0 == t)?
            }
            What::Undo(v) => {
                let c = self.p.values[v].commit;
                let undo = e.revert(&c)?;
                self.p.undos.extend(undo);
                undo.is_some()
            }
            What::Snapshot => {
                let on: Vec<Ak> = e.all_aspects()?.into_iter().filter(|(x, a)| *x == t && a.as_str().starts_with("t:") && !a.signal()).map(|x| x.1).collect();
                let mut any = false;
                for a in on {
                    any |= e.snapshot(&t, &a)?.is_some();
                }
                any
            }
            What::Wait(ms) => {
                self.lp.advance(*ms);
                for p in &mut self.lp.peers {
                    p.tick()?;
                }
                true
            }
            What::Ahead(ms) => {
                self.lp.peers[i].clock.advance(*ms);
                true
            }
            What::Apart => self.apart.insert(x.by),
            What::Meet => {
                let any = !self.apart.is_empty();
                self.apart.clear();
                any
            }
        })
    }

    /// Writer `i` commits purge `m` on `t`; the values held there that `named` picks are noted as purged by it.
    fn purge(&mut self, i: usize, t: Tid, mut m: Mutation, named: impl Fn(&str, &Named) -> bool) -> Result<bool, Error> {
        let p = &mut self.lp.peers[i];
        m.set(t, &ct::PURGE, &p.engine.wall())?;
        let Some(c) = p.engine.commit(m)? else { return Ok(false) };
        for (name, n) in &mut self.p.values {
            if named(name, n) && p.engine.header(&n.commit).is_some() {
                n.purges.push(c);
            }
        }
        Ok(true)
    }

    /// Notes what was just written, and gives every writer not apart what the others not apart
    /// have, what came to be missing again, until nothing new is written on the way.
    fn spread(&mut self) {
        loop {
            for (i, who) in [A, B, C].into_iter().enumerate() {
                let p = &mut self.lp.peers[i];
                let mut new: Vec<_> = p.engine.commit_ids().into_iter().filter(|c| self.seen.insert(*c)).map(|c| (p.engine.header(&c).unwrap().ts, c)).collect();
                new.sort();
                for (_, c) in new {
                    let h = p.engine.header(&c).unwrap();
                    // what a node writes to itself alone reaches no one
                    if h.aspects.iter().all(|a| a.tid == self.p.people[&who] && !ct::is_role_class(a.ak.as_str())) {
                        continue;
                    }
                    self.given[i].insert(self.p.made.len());
                    self.p.made.push(Made { pack: p.engine.package(&c).unwrap().unwrap(), by: who, at: p.engine.wall() });
                }
            }
            let mut moved = false;
            for (i, _) in [A, B, C].into_iter().enumerate().filter(|(_, w)| !self.apart.contains(w)) {
                for (n, x) in self.p.made.iter().enumerate().filter(|(_, x)| !self.apart.contains(&x.by)) {
                    if self.given[i].insert(n) {
                        self.lp.peers[i].receive(&x.pack.bytes, x.pack.blobs.clone()).unwrap();
                        moved = true;
                    }
                }
                let have: Vec<Package> = self.p.made.iter().filter(|x| !self.apart.contains(&x.by)).map(|x| x.pack.clone()).collect();
                let lacks = node::missing(&mut self.lp.peers[i], &have);
                for x in have.iter().filter(|x| lacks.contains(&x.id)) {
                    self.lp.peers[i].receive(&x.bytes, x.blobs.clone()).unwrap();
                }
            }
            if !moved {
                self.lp.peers.iter_mut().for_each(node::compact);
                return;
            }
        }
    }
}
