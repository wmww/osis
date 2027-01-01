//! Undo and redo (notes/undo.md): what a user did, taken back one act at a time, the last first. osis reverts any one
//! commit; which one is this crate's to know. It remembers the commits an app made through it (`Undo::write`), and looks
//! into history for what was made before that.
//!
//! Invariant: nothing but the user's last act in the scope asked about is ever taken back. Where that one cannot be, or
//! cannot be told, this fails `NotUndoable`, and never goes on to an older one.

#![forbid(unsafe_code)]

use osis::core::{CLIENTS, GRANTS, RETENTION};
use osis::{ActorId, Ak, Key, Commit, CommitId, Error, Osis, Place, Reads, Result, Scope, Start, Tid, Time, WriteAt};
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

/// The acts remembered. Minor: what is forgotten is looked for in history, as what was made before this began. At 0 only
/// history is undone; at infinity an app that runs for long holds all it ever did.
const ACTS: usize = 1024;

/// Commits of history read at a time.
const PAGE: usize = 32;

/// Whether `of` has the aspect `ak` of `t` in it. An act on a signal is none to take back.
fn holds(of: &Scope, t: Tid, ak: &Ak) -> bool {
    match of {
        Scope::Thing(x) => *x == t && !ak.signal() && !ak.ephemeral(),
        Scope::Aspects(v) => v.iter().any(|(x, a)| *x == t && a == ak),
        Scope::Commit(_) => false,
    }
}

/// The things `of` is on.
fn things(of: &Scope) -> BTreeSet<Tid> {
    match of {
        Scope::Thing(t) => [*t].into(),
        Scope::Aspects(v) => v.iter().map(|(t, _)| *t).collect(),
        Scope::Commit(_) => BTreeSet::new(),
    }
}

/// What the user did through this app, shared by its clones. Every write of the app goes through it: one made beside it is
/// not known to be the last.
#[derive(Clone, Default)]
pub struct Undo(Arc<Mutex<VecDeque<Act>>>);

/// A commit made here.
#[derive(Clone, Debug)]
struct Act {
    /// None: nobody knows whether it was made (`Error::OutcomeUnknown`), so neither that it is the last nor that one before it is.
    id: Option<CommitId>,
    on: BTreeSet<(Tid, Ak)>,
    /// The things it made.
    made: BTreeSet<Tid>,
    /// The commit it reverts.
    reverts: Option<CommitId>,
    /// How many reverts deep it is: 0 for a change, odd for an undo, even for a redo.
    depth: usize,
}

/// What to look for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Undo,
    Redo,
}

/// What a commit says of a step.
enum Found {
    This,
    Nothing,
    Older,
}

impl Step {
    /// Whether a commit of the user's, not looked at newer ones, is the one to revert.
    fn at(self, depth: usize, out: bool, made: bool) -> Found {
        let undo = depth % 2 == 1;
        match self {
            // (taking back what made the thing would take the thing away)
            _ if made => Found::Nothing,
            Step::Undo if !out && !undo => Found::This,
            Step::Redo if depth == 0 => Found::Nothing,
            Step::Redo if !out && undo => Found::This,
            _ => Found::Older,
        }
    }
}

impl Undo {
    /// A write by the user, remembered once it is committed.
    pub fn write<'d>(&self, db: &'d Osis) -> Write<'d> {
        Write { w: db.write(), undo: self.clone(), on: BTreeSet::new(), made: BTreeSet::new() }
    }

    /// Takes back the user's last act in `of` that stands: the revert made. `None` where there is none; the making of a
    /// thing is no act on it. `NotUndoable` where it cannot be taken back, or cannot be told from history.
    pub fn undo(&self, db: &Osis, of: &Scope) -> Result<Option<CommitId>> {
        self.step(db, of, Step::Undo)
    }

    /// Makes again what the user last undid in `of`, unless they did something else there since: the revert made.
    pub fn redo(&self, db: &Osis, of: &Scope) -> Result<Option<CommitId>> {
        self.step(db, of, Step::Redo)
    }

    /// The commit `undo` would take back, or `redo` the undo it would, failing as they would. In a watch, `r` is what it reads
    /// by, and it moves with the history of `of`.
    pub fn next(&self, db: &Osis, r: &Reads, of: &Scope, redo: bool) -> Result<Option<CommitId>> {
        // (the newest commit there, whoever made it: what moves as anybody writes)
        r.history(of, Start::Newest, 1)?;
        let acts = self.acts().clone();
        let Some((id, _)) = next(&acts, db, r, of, if redo { Step::Redo } else { Step::Undo })? else { return Ok(None) };
        db.write().revert(id)?;
        Ok(Some(id))
    }

    fn acts(&self) -> MutexGuard<'_, VecDeque<Act>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn step(&self, db: &Osis, of: &Scope, step: Step) -> Result<Option<CommitId>> {
        // (held throughout, so two steps at once take back two acts)
        let mut acts = self.acts();
        let Some((back, depth)) = next(&acts, db, db, of, step)? else { return Ok(None) };
        let on = match acts.iter().find(|a| a.id == Some(back)) {
            Some(a) => a.on.clone(),
            None => one(db, back)?.iter().flat_map(Commit::parts).map(|(t, ak, _)| (t, ak.clone())).collect(),
        };
        let mut w = db.write();
        w.revert(back)?;
        made(&mut acts, w.commit(), Act { id: None, on, made: BTreeSet::new(), reverts: Some(back), depth: depth + 1 })
    }
}

/// Remembers `a`, committed as `r` says: none that changed nothing or did not apply.
fn made(acts: &mut VecDeque<Act>, r: Result<Option<CommitId>>, a: Act) -> Result<Option<CommitId>> {
    if let Ok(Some(_)) | Err(Error::OutcomeUnknown) = r {
        acts.push_back(Act { id: r.as_ref().ok().copied().flatten(), ..a });
        while acts.len() > ACTS {
            acts.pop_front();
        }
    }
    r
}

/// The commit `step` in `of` reverts, and how many reverts deep it is.
fn next(acts: &VecDeque<Act>, db: &Osis, r: &Reads, of: &Scope, step: Step) -> Result<Option<(CommitId, usize)>> {
    // those reverted by one in effect: a revert is newer than what it reverts
    let mut out = BTreeSet::new();
    for a in acts.iter().rev() {
        let gone = a.id.is_some_and(|id| out.contains(&id));
        if !gone {
            out.extend(a.reverts);
        }
        if !a.on.iter().any(|(t, ak)| holds(of, *t, ak)) {
            continue;
        }
        match step.at(a.depth, gone, things(of).iter().any(|t| a.made.contains(t))) {
            _ if a.id.is_none() => return Err(Error::NotUndoable),
            Found::This => return Ok(a.id.map(|id| (id, a.depth))),
            Found::Nothing => return Ok(None),
            Found::Older => {}
        }
    }
    before(acts, db, r, of, step)
}

/// `next` among what is not remembered: the user's newest commit in history, where history tells that it is the newest.
///
/// Invariant: an act `b` of the user's newer than the one found would show. One is gone from history only once something was
/// written in its place, and the setting as it is now would show it until then: so what took its place is there, newer than `b`, and
/// can be taken back only while `b`, which it replaced, is kept. So each newer commit of somebody else has to be one that can
/// be. No clock is asked, and a `b` that said for itself to go once replaced is found out the same way.
fn before(acts: &VecDeque<Act>, db: &Osis, r: &Reads, of: &Scope, step: Step) -> Result<Option<(CommitId, usize)>> {
    let me = Me::of(db)?;
    let since = kept_since(r, of)?;
    let (mut from, mut others) = (Start::Newest, Vec::new());
    loop {
        let page = r.history(of, from, PAGE)?;
        for c in &page.items {
            from = Start::Before(c.place);
            // (who holds which role is no change to take back)
            if c.parts().all(|(_, ak, _)| *ak == GRANTS.name()) || acts.iter().any(|a| a.id == Some(c.id)) {
                continue;
            }
            if !me.made(c) {
                others.push(c.id);
                continue;
            }
            let Some(depth) = depth(r, &me, c)? else { return Err(Error::NotUndoable) };
            match step.at(depth, !c.in_effect, c.parts().any(|(_, ak, _)| ak.as_str() == "created.0")) {
                Found::This if since.is_some_and(|s| s <= c.place) => {
                    for o in others {
                        db.write().revert(o)?;
                    }
                    return Ok(Some((c.id, depth)));
                }
                Found::This => return Err(Error::NotUndoable),
                Found::Nothing => return Ok(None),
                Found::Older => {}
            }
        }
        if !page.more || page.items.is_empty() {
            // (a thing that keeps none may hide an act)
            return if since.is_none() { Err(Error::NotUndoable) } else { Ok(None) };
        }
    }
}

fn one(r: &Reads, c: CommitId) -> Result<Option<Commit>> {
    Ok(r.history(&Scope::Commit(c), Start::Oldest, 1)?.items.pop())
}

/// How many reverts deep `c` is, from the user's own act: a revert of somebody else's commit is one. None where a commit it
/// reverts is not in history, so that an undo and a redo look alike.
fn depth(r: &Reads, me: &Me, c: &Commit) -> Result<Option<usize>> {
    let (mut n, mut next, mut mine) = (0usize, c.reverts, true);
    while let Some(x) = next {
        let Some(c) = one(r, x)? else { return Ok(None) };
        (n, next, mine) = (n + 1, c.reverts, me.made(&c));
    }
    Ok(Some(if mine { n } else { n.saturating_sub(1) }))
}

/// Whose commits are the user's: this handle's, as whichever actor it wrote them. What a client of the node made is not the
/// node's.
struct Me {
    actor: ActorId,
    clients: Vec<ActorId>,
}

impl Me {
    fn of(db: &Osis) -> Result<Me> {
        let actor = db.actor();
        // (a client is not shown the node root, and has none of its own)
        let clients = if db.role(db.node_root())?.is_some() { db.at(db.node_root(), CLIENTS).get()?.unwrap_or_default().into_keys().collect() } else { Vec::new() };
        Ok(Me { actor, clients })
    }

    fn made(&self, c: &Commit) -> bool {
        let mut by = std::iter::once(&c.author).chain(&c.behind);
        by.clone().any(|a| *a == self.actor) && !by.any(|a| self.clients.contains(a))
    }
}

/// From where on every commit in `of` was history when it was made, and is while nothing replaces it. None: some aspect there
/// keeps nothing now.
fn kept_since(r: &Reads, of: &Scope) -> Result<Option<Place>> {
    let mut since = Place::at(Time(0));
    for t in things(of) {
        let Some(s) = r.at(t, RETENTION).get()? else { return Ok(None) };
        let entry = |ak: &Ak| s.rules.get(ak).or(s.default.as_ref());
        let all: Vec<_> = match of {
            Scope::Aspects(v) => v.iter().filter(|(x, _)| *x == t).map(|(_, ak)| entry(ak)).collect(),
            _ => s.rules.keys().filter(|ak| holds(of, t, ak)).map(entry).chain([s.default.as_ref()]).collect(),
        };
        if all.iter().any(|e| e.is_none_or(|e| e.history.is_none())) {
            return Ok(None);
        }
        // (of one aspect alone, what an earlier setting did not keep of it took the older act too)
        if !matches!(of, Scope::Aspects(v) if v.len() == 1) {
            let set = r.history(&Scope::Aspects(vec![(t, RETENTION.name())]), Start::Newest, 1)?;
            let Some(c) = set.items.first() else { return Ok(None) };
            since = since.max(c.place);
        }
    }
    Ok(Some(since))
}

/// A write of the user's (`Undo::write`): an `osis::Write` that is remembered with what it is on.
#[must_use = "a Write does nothing until commit()"]
pub struct Write<'d> {
    w: osis::Write<'d>,
    undo: Undo,
    on: BTreeSet<(Tid, Ak)>,
    made: BTreeSet<Tid>,
}

impl<'d> Write<'d> {
    /// `osis::Write::create`.
    pub fn create(&mut self, admin: ActorId, ends: Option<Time>) -> Result<Tid> {
        let t = self.w.create(admin, ends)?;
        self.made.insert(t);
        Ok(t)
    }

    /// `osis::Write::at`.
    pub fn at<K: Key>(&mut self, thing: Tid, key: K) -> WriteAt<'_, 'd, K> {
        if let Ok(ak) = Ak::new(key.ak()) {
            self.on.insert((thing, ak));
        }
        self.w.at(thing, key)
    }

    /// `osis::Write::commit`.
    pub fn commit(self) -> Result<Option<CommitId>> {
        // Invariant: whoever sees the commit finds it here, as they wait for this lock
        let mut acts = self.undo.acts();
        made(&mut acts, self.w.commit(), Act { id: None, on: self.on, made: self.made, reverts: None, depth: 0 })
    }
}
