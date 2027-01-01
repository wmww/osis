//! Undo and redo (notes/undo.md): what a user did, taken back one act at a time, the last first. osis reverts any one
//! commit; which one is this crate's to know. It remembers the commits an app made through it (`Undo::write`), and looks
//! into history for what was made before that.
//!
//! Invariant: nothing but the user's last act in the scope asked about is ever taken back. Where that one cannot be, or
//! cannot be told, this fails `NotUndoable`, and never goes on to an older one.

#![forbid(unsafe_code)]

use osis::core::{GRANTS, RETENTION, RetentionEntry};
use osis::{ActorId, Ak, AspectKey, Commit, CommitId, Error, History, Osis, Reads, Result, Scope, Start, Tid, Time, WriteAt};
use std::collections::{BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

/// The acts remembered. Minor: what is forgotten is looked for in history, as what was made before this began. At 0 only
/// history is undone; at infinity an app that runs for long holds all it ever did.
const ACTS: usize = 1024;

/// Commits of history read at a time.
const PAGE: usize = 32;

/// Where the user is: what Undo there takes back is their last act on it. A thing's durable values, or one aspect.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum On {
    /// The whole thing.
    Thing(Tid),
    /// One aspect of it.
    Aspect(Tid, Ak),
}

impl On {
    fn thing(&self) -> Tid {
        match self {
            On::Thing(t) | On::Aspect(t, _) => *t,
        }
    }

    fn holds(&self, t: Tid, ak: &Ak) -> bool {
        match self {
            On::Thing(x) => *x == t && !ak.signal() && !ak.ephemeral(),
            On::Aspect(x, a) => *x == t && a == ak,
        }
    }

    fn scope(&self) -> Scope {
        match self {
            On::Thing(t) => Scope::Thing(*t),
            On::Aspect(t, a) => Scope::Aspects(vec![(*t, a.clone())]),
        }
    }
}

/// What the user did through this app, shared by its clones. Every write of the app goes through it: one made beside it is
/// not known to be the last.
#[derive(Clone, Default)]
pub struct Undo(Arc<Mutex<VecDeque<Act>>>);

/// A commit made here.
#[derive(Clone, Debug)]
struct Act {
    id: CommitId,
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

    /// Takes back the user's last act on `on` that stands: the revert made. `None` where there is none; the making of the
    /// thing is no act on it. `NotUndoable` where it cannot be taken back, or cannot be told from history.
    pub fn undo(&self, db: &Osis, on: &On) -> Result<Option<CommitId>> {
        self.step(db, on, Step::Undo)
    }

    /// Makes again what the user last undid on `on`, unless they did something else there since: the revert made.
    pub fn redo(&self, db: &Osis, on: &On) -> Result<Option<CommitId>> {
        self.step(db, on, Step::Redo)
    }

    /// Whether `undo` would take something back, failing as it would. In a watch, `r` is what it reads by, and it moves with
    /// the history of `on`.
    pub fn can_undo(&self, db: &Osis, r: &Reads, on: &On) -> Result<bool> {
        // (the newest commit there, whoever made it: what moves as anybody writes)
        r.history(&on.scope(), Start::Newest, 1)?;
        let acts = self.acts().clone();
        match next(&acts, db, r, on, Step::Undo)? {
            Some((id, _)) => db.write().revert(id).map(|()| true),
            None => Ok(false),
        }
    }

    fn acts(&self) -> MutexGuard<'_, VecDeque<Act>> {
        self.0.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn step(&self, db: &Osis, on: &On, step: Step) -> Result<Option<CommitId>> {
        // (held throughout, so two steps at once take back two acts)
        let mut acts = self.acts();
        let Some((of, depth)) = next(&acts, db, db, on, step)? else { return Ok(None) };
        let mut w = db.write();
        w.revert(of)?;
        let Some(id) = w.commit()? else { return Ok(None) };
        let touched = match acts.iter().find(|a| a.id == of) {
            Some(a) => a.on.clone(),
            None => one(db, of)?.iter().flat_map(Commit::parts).map(|(t, ak, _)| (t, ak.clone())).collect(),
        };
        push(&mut acts, Act { id, on: touched, made: BTreeSet::new(), reverts: Some(of), depth: depth + 1 });
        Ok(Some(id))
    }
}

fn push(acts: &mut VecDeque<Act>, a: Act) {
    acts.push_back(a);
    while acts.len() > ACTS {
        acts.pop_front();
    }
}

/// The commit `step` on `on` reverts, and how many reverts deep it is.
fn next(acts: &VecDeque<Act>, db: &Osis, r: &Reads, on: &On, step: Step) -> Result<Option<(CommitId, usize)>> {
    // those reverted by one in effect: a revert is newer than what it reverts
    let mut out = BTreeSet::new();
    for a in acts.iter().rev() {
        let gone = out.contains(&a.id);
        if !gone {
            out.extend(a.reverts);
        }
        if !a.on.iter().any(|(t, ak)| on.holds(*t, ak)) {
            continue;
        }
        match step.at(a.depth, gone, a.made.contains(&on.thing())) {
            Found::This => return Ok(Some((a.id, a.depth))),
            Found::Nothing => return Ok(None),
            Found::Older => {}
        }
    }
    before(acts, db, r, on, step)
}

/// `next` among what is not remembered: the user's newest commit in history, where history tells that it is the newest.
fn before(acts: &VecDeque<Act>, db: &Osis, r: &Reads, on: &On, step: Step) -> Result<Option<(CommitId, usize)>> {
    let me = Me::of(db)?;
    let kept = Kept::of(r, on)?;
    let mut from = Start::Newest;
    loop {
        let page = r.history(&on.scope(), from, PAGE)?;
        for c in &page.items {
            from = Start::Before(c.place);
            // (who holds which role is no change to take back)
            if !me.made(c) || c.parts().all(|(_, ak, _)| *ak == GRANTS.name()) || acts.iter().any(|a| a.id == c.id) {
                continue;
            }
            let depth = depth(r, c)?;
            match step.at(depth, !c.in_effect, c.parts().any(|(_, ak, _)| ak.as_str() == "created.0")) {
                Found::This if kept.tells(c) => return Ok(Some((c.id, depth))),
                Found::This => return Err(Error::NotUndoable),
                Found::Nothing => return Ok(None),
                Found::Older => {}
            }
        }
        if !page.more || page.items.is_empty() {
            // (a thing that keeps none may hide an act)
            return if kept.nothing() { Err(Error::NotUndoable) } else { Ok(None) };
        }
    }
}

fn one(r: &Reads, c: CommitId) -> Result<Option<Commit>> {
    Ok(r.history(&Scope::Commit(c), Start::Oldest, 1)?.items.pop())
}

/// How many reverts deep `c` is.
fn depth(r: &Reads, c: &Commit) -> Result<usize> {
    let (mut n, mut next) = (0, c.reverts);
    while let Some(x) = next {
        n += 1;
        next = one(r, x)?.and_then(|c| c.reverts);
    }
    Ok(n)
}

/// Whose commits are the user's: this handle's, as whichever actor it wrote them. What a client of the node made is not the
/// node's.
struct Me {
    actor: ActorId,
    clients: Vec<ActorId>,
}

impl Me {
    fn of(db: &Osis) -> Result<Me> {
        let actor = db.author();
        let clients = if actor == db.node_actor() { db.clients()?.into_iter().map(|c| c.actor).collect() } else { Vec::new() };
        Ok(Me { actor, clients })
    }

    fn made(&self, c: &Commit) -> bool {
        let mut by = std::iter::once(&c.author).chain(&c.behind);
        by.clone().any(|a| *a == self.actor) && !by.any(|a| self.clients.contains(a))
    }
}

/// From when on the history of an `On` holds every commit made there: what is older may hide a newer one, which is gone.
struct Kept {
    /// How long what is replaced stays; zero: nothing is kept.
    ms: u64,
    /// Of a whole thing: when its setting was written. An aspect may have kept nothing before.
    since: Option<Time>,
    now: u64,
}

impl Kept {
    fn of(r: &Reads, on: &On) -> Result<Kept> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| ms(d));
        let none = Kept { ms: 0, since: None, now };
        let Some(s) = r.at(on.thing(), RETENTION).get()? else { return Ok(none) };
        // the shortest of what it keeps there
        let keeps = |e: Option<&RetentionEntry>| match e {
            Some(e) if !e.purge_on_replace => match e.history {
                Some(History::Forever) => u64::MAX,
                Some(History::AfterReplaced(d)) => ms(d),
                None => 0,
            },
            _ => 0,
        };
        Ok(match on {
            On::Aspect(_, ak) => Kept { ms: keeps(s.rules.get(ak).or(s.default.as_ref())), ..none },
            On::Thing(t) => {
                let least = s.rules.iter().filter(|(ak, _)| on.holds(*t, ak)).map(|(_, e)| keeps(Some(e))).chain([keeps(s.default.as_ref())]).min();
                let set = r.history(&Scope::Aspects(vec![(*t, RETENTION.name())]), Start::Newest, 1)?;
                match set.items.first() {
                    Some(c) => Kept { ms: least.unwrap_or(0), since: Some(c.time), now },
                    None => none,
                }
            }
        })
    }

    fn nothing(&self) -> bool {
        self.ms == 0
    }

    /// Whether no newer commit than `c` can have left the history: one that did was replaced longer ago than is kept, so it
    /// was made before then.
    fn tells(&self, c: &Commit) -> bool {
        c.time.0.saturating_add(self.ms) > self.now && self.since.is_none_or(|t| t <= c.time)
    }
}

fn ms(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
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
    pub fn at<K: AspectKey>(&mut self, thing: Tid, key: K) -> WriteAt<'_, 'd, K> {
        if let Ok(ak) = Ak::new(key.ak()) {
            self.on.insert((thing, ak));
        }
        self.w.at(thing, key)
    }

    /// `osis::Write::commit`.
    pub fn commit(self) -> Result<Option<CommitId>> {
        // Invariant: whoever sees the commit finds it here, as they wait for this lock
        let mut acts = self.undo.acts();
        let id = self.w.commit()?;
        if let Some(id) = id {
            push(&mut acts, Act { id, on: self.on, made: self.made, reverts: None, depth: 0 });
        }
        Ok(id)
    }
}
