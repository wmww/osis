//! Commits (notes/api.md Commits; spec/history.md §13 Listing): one `Commit` for every commit the API shows, in
//! `Reads::history` or heard by `on_fire`. A part is shown while it is in accessible history, purged ones by their headers.
//! Nothing is stored for it: a revert is a commit naming the commit it reverts, and a commit is in effect while no revert in
//! effect names it.

use crate::commit_id::{CommitId, Place, Start};
use crate::error::{Error, Result};
use crate::handle::{Inner, Osis, Reads};
use crate::port::method;
use crate::read::{Reader, ak_of, lenient};
use crate::watch::{Heard, Hearing, digest};
use osis_base::{ActorId, Ak, Tid, Time, Value};
use osis_engine::engine::listing::{CommitPos, CommitRow, PartBody, PartRow};
use osis_schema::{AspectKey, SignalKey};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Weak;

/// Commits of a page at most. Resource bound against a caller asking for everything at once under
/// the engine lock: past it a page ends early and says `more`. 0 would read nothing, infinity a
/// whole scope in one call.
#[doc(hidden)]
pub const COMMIT_PAGE: usize = 256;

/// What `Reads::history` is asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    /// A thing's durable values: every aspect of it but signals and what is ephemeral.
    Thing(Tid),
    /// These aspects: a value's edits, a signal's fires.
    Aspects(Vec<(Tid, Ak)>),
    /// One commit, and after it each that replaced a fire of it (`WriteAt::replace`), every one as it was written.
    /// Nothing for a commit that is itself a replacement: it shows at the fire it replaces.
    Commit(CommitId),
}

/// A page of what there is, in the order asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page<T> {
    /// What is on it.
    pub items: Vec<T>,
    /// There may be more that way, past the last.
    pub more: bool,
}

/// What a commit wrote at one aspect.
#[derive(Clone, Debug, PartialEq)]
pub enum Body<T> {
    /// Its value. `None`: it wrote no whole value of the key's type, as a removal or an edit inside the value does not.
    Value(Option<T>),
    /// It was purged, by this actor where that is known here.
    Purged(Option<ActorId>),
    /// It has not reached this node yet.
    NotHere,
    /// It is above the read limit.
    TooLarge,
}

/// One aspect's part of a commit.
#[derive(Clone, Debug, PartialEq)]
pub struct Part<T> {
    /// What it wrote there. Of a fire that was replaced (`WriteAt::replace`), what replaced it last.
    pub body: Body<T>,
    /// The place of the commit that replaced it last, where `body` is that one's.
    pub edited: Option<Place>,
}

/// Reports a typed read's `Mismatch` at the node a commit was read from. Not part of what a
/// commit is: commits compare equal whatever it holds.
#[derive(Clone, Default)]
struct Reporter(Option<Weak<Inner>>);

impl PartialEq for Reporter {
    fn eq(&self, _: &Reporter) -> bool {
        true
    }
}

impl std::fmt::Debug for Reporter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

/// A commit, with its parts where it was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    /// Its name.
    pub id: CommitId,
    /// The actor it was written as, as everybody sees it. Verified.
    pub author: ActorId,
    /// Who wrote it as `author`, as far as this node may see: the actor whose role on `author`'s thing was used, then
    /// who wrote as that one, and so on. Empty for whoever has no role on that thing, and where `author` is a node.
    pub behind: Vec<ActorId>,
    /// When it was written, by its writer's clock.
    pub time: Time,
    /// Where it is among others (`Start`).
    pub place: Place,
    /// The commit it reverts.
    pub reverts: Option<CommitId>,
    /// No revert that is itself in effect reverts it.
    pub in_effect: bool,
    parts: Vec<(Tid, Ak, Part<Value>)>,
    report: Reporter,
}

impl Commit {
    /// Its part on `key` of `thing`, read as `key`'s type. `None`: it has none there that is shown.
    pub fn at<K: AspectKey>(&self, thing: Tid, key: K) -> Option<Part<K::T>> {
        let ak = ak_of(&key).ok()?;
        let (_, _, p) = self.parts.iter().find(|(pt, pa, _)| *pt == thing && *pa == ak)?;
        let body = match &p.body {
            Body::Value(v) => Body::Value(v.as_ref().and_then(|v| {
                lenient(thing, &ak, key.decode(v), |d| {
                    if let Some(i) = self.report.0.as_ref().and_then(Weak::upgrade) {
                        Osis::internal(i, None).engine(|e| e.notify(d));
                    }
                })
            })),
            Body::Purged(by) => Body::Purged(*by),
            Body::NotHere => Body::NotHere,
            Body::TooLarge => Body::TooLarge,
        };
        Some(Part { body, edited: p.edited })
    }

    /// Every part shown, whatever its type.
    pub fn parts(&self) -> impl Iterator<Item = (Tid, &Ak, &Part<Value>)> {
        self.parts.iter().map(|(t, a, p)| (*t, a, p))
    }

    /// What its bodies take of a page's byte bound.
    fn bytes(&self) -> usize {
        self.parts.iter().fold(0usize, |n, (_, _, p)| {
            n.saturating_add(match &p.body {
                Body::Value(Some(v)) => osis_base::cbor::encoded_len(v),
                Body::TooLarge => usize::MAX,
                _ => 0,
            })
        })
    }

    /// A commit of these fields, reporting nowhere (`reporting`).
    pub(crate) fn of(place: Place, author: ActorId, behind: Vec<ActorId>, reverts: Option<CommitId>, in_effect: bool, parts: Vec<(Tid, Ak, Part<Value>)>) -> Commit {
        Commit { id: CommitId(place.0.id), author, behind, time: place.0.ts.wall_ms(), place, reverts, in_effect, parts, report: Reporter::default() }
    }

    /// Reports mismatches at `db`'s node (a commit a thin client read).
    pub(crate) fn reporting(mut self, db: &Reads) -> Commit {
        self.report = Reporter(Some(std::sync::Arc::downgrade(&db.inner)));
        self
    }
}

impl Scope {
    /// Whether a part on `ak` of `tid` is in it.
    fn holds(&self, tid: Tid, ak: &Ak) -> bool {
        match self {
            Scope::Thing(t) => *t == tid && !ak.ephemeral() && !ak.signal(),
            Scope::Aspects(v) => v.iter().any(|(t, a)| *t == tid && a == ak),
            Scope::Commit(_) => true,
        }
    }

    /// The things it is on.
    fn things(&self, r: &Reader<'_>) -> BTreeSet<Tid> {
        match self {
            Scope::Thing(t) => [*t].into(),
            Scope::Aspects(v) => v.iter().map(|(t, _)| *t).collect(),
            Scope::Commit(c) => r.v.header(&c.0).iter().flat_map(|h| h.aspects.iter().map(|a| a.tid)).filter(|t| !r.hidden(*t)).collect(),
        }
    }
}

/// Which commits are in effect, each judged once for a page.
#[derive(Default)]
struct Effect(HashMap<CommitId, bool>);

impl Effect {
    /// No revert in effect reverts it (reverts are newer than what they revert, so this ends).
    fn of(&mut self, e: &osis_engine::View, c: CommitId) -> bool {
        if let Some(b) = self.0.get(&c) {
            return *b;
        }
        let b = !e.reverters(&c.0).into_iter().any(|r| self.of(e, CommitId(r)));
        self.0.insert(c, b);
        b
    }
}

/// `row` as a `Commit` with its valid parts in `scope`, its links read up to `limit` bytes; `None` where there is none. A
/// link whose value cannot be read here (a blob to come, or another's bad link: no one's error) reads as not here; any other
/// failure is returned.
fn commit_of(r: &mut Reader<'_>, effect: &mut Effect, row: CommitRow, scope: &Scope, limit: usize) -> Result<Option<Commit>> {
    let mut parts = Vec::with_capacity(row.parts.len());
    for p in row.parts {
        // (what this node wrote and nobody takes is no history: two nodes tell one: notes/api-design.md, statement 7)
        if !p.valid || !scope.holds(p.tid, &p.ak) {
            continue;
        }
        let body = match p.body {
            PartBody::Held(None) => Body::Value(None),
            PartBody::Held(Some(v)) => match r.materialized(&p.tid, &p.ak, row.id, v, limit) {
                Ok(v) => Body::Value(Some(v)),
                Err(Error::TooLarge { .. }) => Body::TooLarge,
                Err(Error::Invalid(_)) => Body::NotHere,
                Err(e) => return Err(e),
            },
            PartBody::TooLarge => Body::TooLarge,
            PartBody::Purged(by) => Body::Purged(r.v.header(&by).map(|h| h.author())),
            PartBody::Dropped | PartBody::NotFetched => Body::NotHere,
        };
        parts.push((p.tid, p.ak, Part { body, edited: p.version.map(Place) }));
    }
    if parts.is_empty() {
        return Ok(None);
    }
    let id = CommitId(row.id);
    let behind = crate::read::behind(&r.v, &id.0, r.acting);
    Ok(Some(Commit::of(Place::of(row.ts, id), row.author, behind, row.undoes.map(CommitId), effect.of(&r.v, id), parts)))
}

impl Reads {
    /// A page of the commits in `of`, at most `limit`, each with its parts there alone. What it shows is the history the thing
    /// keeps (`core::RETENTION`), so an aspect keeping none has none, its current value's writer included. Nothing for what
    /// is not here or may not be read. A page costs what it shows, however long the history and however much else the
    /// commits wrote.
    pub fn history(&self, of: &Scope, from: Start, limit: usize) -> Result<Page<Commit>> {
        self.history_within(of, from, limit, usize::MAX)
    }

    /// `history`, at most `budget` bytes of bodies.
    pub(crate) fn history_within(&self, of: &Scope, from: Start, limit: usize, budget: usize) -> Result<Page<Commit>> {
        let p: Page<Commit> = if self.has_store() {
            let at = of.clone();
            self.read_answer(|| format!("history {of:?} {from:?} {limit}"), digest, move |r| page(r, &at, from, limit, budget))?
        } else {
            self.forward(method::HISTORY, (of.clone(), from, limit))?
        };
        Ok(Page { items: p.items.into_iter().map(|c| c.reporting(self)).collect(), more: p.more })
    }

    /// What a hearing of signal `(t, ak)` is told of `id` at this engine: the commit read now, or `fired`, an
    /// ephemeral signal's commit as it arrived (nobody holds it); `None` when it is not one shown there.
    pub(crate) fn commit_told_here(&self, t: Tid, ak: &Ak, id: CommitId, fired: Option<CommitRow>) -> Result<Option<Commit>> {
        let c = self.read_local(|r| {
            if !r.shows(&t) {
                return Ok(None);
            }
            let (limit, v) = (r.limit, r.v.clone());
            let row = match fired {
                Some(row) => Some(row),
                None => v.commit_row(&id.0, &|x| *x == t, limit)?,
            };
            match row {
                Some(row) => commit_of(r, &mut Effect::default(), row, &Scope::Aspects(vec![(t, ak.clone())]), limit),
                None => Ok(None),
            }
        })?;
        Ok(c.map(|c| c.reporting(self)))
    }
}

impl Osis {
    /// Calls `f` for each fire of `signal` on `thing` from now on, as it then reads: one made, here or elsewhere, a late
    /// one too; one its author replaced; one purged. An ephemeral signal's fire is told once, as it arrives, and is held
    /// by nobody. `Err` where fires may have been missed, as where a client lost its node: read the history again; it
    /// goes on. To miss nothing, begin to listen before reading the history.
    pub fn on_fire<K: SignalKey>(&self, thing: Tid, signal: K, mut f: impl FnMut(Result<Commit>) + Send + 'static) -> Hearing {
        let d = &self.inner.dispatch;
        let ak = match ak_of(&signal) {
            Ok(ak) => ak,
            Err(e) => {
                f(Err(e));
                return d.hear(0, None, None, Box::new(|_, _| {}));
            }
        };
        if !self.has_store() {
            return self.hear_far(thing, ak, f);
        }
        self.locked(|l| {
            l.engine().listen_commits(d.heard_on());
            d.hear(l.seq + 1, Some((thing, ak.clone())), self.acting, Box::new(move |db, x| {
                // (one it may not read, or not shown any more, is not told)
                if let Heard::Commit { id, fired } = x
                    && let Some(c) = db.commit_told_here(thing, &ak, CommitId(id), fired).transpose()
                {
                    f(c);
                }
            }))
        })
    }
}

/// The aspects `scope` names, of those this may read.
fn aspects(r: &Reader<'_>, scope: &Scope) -> Vec<(Tid, Ak)> {
    match scope {
        Scope::Thing(t) if r.hidden(*t) => Vec::new(),
        Scope::Thing(t) => r.v.aspects_of(t).into_iter().filter(|a| scope.holds(*t, a)).map(|a| (*t, a)).collect(),
        Scope::Aspects(v) => v.iter().filter(|(t, _)| !r.hidden(*t)).cloned().collect(),
        Scope::Commit(_) => Vec::new(),
    }
}

/// `Reads::history`.
fn page(r: &mut Reader<'_>, scope: &Scope, start: Start, limit: usize, budget: usize) -> Result<Page<Commit>> {
    for t in scope.things(r) {
        r.pending(t)?;
    }
    let budget = budget.min(r.limit);
    let limit = limit.min(COMMIT_PAGE);
    let mut walk = Walk { scope, from: start, aks: aspects(r, scope), of: None };
    if let Scope::Commit(c) = scope {
        walk.of = Some(written(r, *c, budget)?);
    }
    let (mut items, mut used, mut effect) = (Vec::new(), 0usize, Effect::default());
    loop {
        let places = walk.next(r);
        if places.is_empty() {
            return Ok(Page { items, more: false });
        }
        for p in places {
            drop(osis_base::costs::span("listing: place walked"));
            let Some(row) = walk.row(r, &p, budget)? else { continue };
            let Some(c) = commit_of(r, &mut effect, row, scope, budget)? else { continue };
            if items.len() == limit || used > budget {
                return Ok(Page { items, more: true });
            }
            // (a link counts by what it leads to: a page fits what a reply carries)
            used = used.saturating_add(c.bytes());
            items.push(c);
        }
    }
}

/// A walk of the places a page may show.
struct Walk<'a> {
    scope: &'a Scope,
    from: Start,
    aks: Vec<(Tid, Ak)>,
    /// Of `Scope::Commit`: its places, each with the fires that commit replaced.
    of: Option<BTreeMap<CommitPos, Vec<(Tid, Ak)>>>,
}

impl Walk<'_> {
    /// The next places, in order; none at the end.
    fn next(&mut self, r: &Reader<'_>) -> Vec<CommitPos> {
        /// Places read at a time: what a page reads past what it shows, against a step each.
        const STEP: usize = 64;
        let places = match &self.of {
            None => r.v.places(&self.aks, self.from.into(), STEP),
            Some(all) => {
                let past = |p: &CommitPos| match self.from {
                    Start::Before(Place(at)) => *p < at,
                    Start::After(Place(at)) => *p > at,
                    _ => true,
                };
                let it = all.keys().copied().filter(past);
                if self.from.newer() { it.take(STEP).collect() } else { it.rev().take(STEP).collect() }
            }
        };
        if let Some(last) = places.last() {
            self.from = if self.from.newer() { Start::After(Place(*last)) } else { Start::Before(Place(*last)) };
        }
        places
    }

    /// The commit at `p`, with what is listed of it.
    fn row(&self, r: &Reader<'_>, p: &CommitPos, budget: usize) -> Result<Option<CommitRow>> {
        let v = &r.v;
        let shown = |t: &Tid| r.shows(t);
        match (self.scope, &self.of) {
            (Scope::Commit(c), _) if c.0 == p.id => as_written(r, p.id, budget),
            (_, Some(all)) => {
                let Some(mut row) = v.commit_row(&p.id, &|_| false, budget)? else { return Ok(None) };
                for (t, ak) in all.get(p).into_iter().flatten() {
                    row.parts.extend(written_part(r, p.id, *t, ak, budget)?);
                }
                Ok(Some(row))
            }
            (_, None) if !v.listed_at(&p.id, &self.aks)? => Ok(None),
            (_, None) => {
                drop(osis_base::costs::span("listing: commit read"));
                let on: BTreeSet<Tid> = self.aks.iter().map(|(t, _)| *t).collect();
                Ok(v.commit_row(&p.id, &|t| on.contains(t) && shown(t), budget)?)
            }
        }
    }
}

/// Commit `id`'s part on `(t, ak)` as it was written, replaced or not.
fn written_part(r: &Reader<'_>, id: osis_base::CommitId, t: Tid, ak: &Ak, budget: usize) -> Result<Option<PartRow>> {
    drop(osis_base::costs::span("listing: commit read"));
    let row = r.v.version_row(&id, &t, ak, &|x| *x == t, budget)?;
    Ok(row.and_then(|row| row.parts.into_iter().find(|p| p.tid == t && p.ak == *ak)))
}

/// Commit `id` with each part it may show, as written.
fn as_written(r: &Reader<'_>, id: osis_base::CommitId, budget: usize) -> Result<Option<CommitRow>> {
    drop(osis_base::costs::span("listing: commit read"));
    let Some(mut row) = r.v.commit_row(&id, &|t| r.shows(t), budget)? else { return Ok(None) };
    for p in &mut row.parts {
        if p.version.is_some()
            && let Some(x) = written_part(r, id, p.tid, &p.ak, budget)?
        {
            *p = x;
        }
    }
    Ok(Some(row))
}

/// Where commit `id` and what replaced its fires are, each replacement with the fires it replaced. None where nothing of
/// `id` is shown.
fn written(r: &Reader<'_>, id: CommitId, budget: usize) -> Result<BTreeMap<CommitPos, Vec<(Tid, Ak)>>> {
    let mut all: BTreeMap<CommitPos, Vec<(Tid, Ak)>> = BTreeMap::new();
    let Some(row) = r.v.commit_row(&id.0, &|t| r.shows(t), budget)? else { return Ok(all) };
    for p in row.parts.iter().filter(|p| p.valid) {
        all.entry(CommitPos { ts: row.ts, id: id.0 }).or_default();
        // (the fire's own place comes first)
        for at in r.v.version_places(&p.tid, &p.ak, &id.0, Start::Oldest.into(), usize::MAX).into_iter().skip(1) {
            all.entry(at).or_default().push((p.tid, p.ak.clone()));
        }
    }
    Ok(all)
}
