//! Reads (notes/api.md Reads): synchronous reads of local state, large values materialized up to the bound, typed reads failing
//! with the path. Each can be made inside a watch's reading (`Reads::read_answer`).

use crate::error::{Error, Result};
use crate::handle::{Reads, Seen};
use crate::syncing::Statuses;
use crate::watch::{digest, lock, value_digest};
use crate::commit_id::{CommitId, CommitPos};
use osis_base::{ActorId, Ak, Role, Tid, Ts, Value, Time};
use osis_engine::{Engine, Note, View};
use std::sync::Mutex;
use osis_schema::{AspectKey, ValueKey};
use osis_schema::{Codec, Path, PathError, PathErrorKind, Schema, Step, Type, misplaced_link, type_at, typed_read, value_at};

/// A role of one actor on a thing: what `Osis::set_role` makes, and `core::GRANTS` reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grant {
    /// The role.
    pub role: Role,
    /// The actor may add new actors, up to its own role.
    pub may_grant: bool,
    /// Whether the actor reads what was written before its first grant. If not, it reads the thing's current values as they
    /// stood at that grant, then every write after it, but no commit from before: no earlier version, no past
    /// fire of a signal (a chat's past messages), no listed history, on any of its nodes nor
    /// through anyone it grants. A shared document shows its text, not the edits that made it. A value with an end of its own
    /// written before reads absent to it. Keeping it from an actor needs admin.
    ///
    /// Showing it is never undone: an actor that has read it keeps it, so making this `false` is `Invalid`.
    pub history: bool,
}

impl Codec for Grant {
    fn to_value(&self) -> Value {
        // (written by nobody: `roles.0` changes by role commits)
        osis_schema::core_types::Grant { role: self.role, may_grant: self.may_grant, floor: None }.to_value()
    }
    fn from_value(v: &Value) -> std::result::Result<Grant, PathError> {
        let g = osis_schema::core_types::Grant::from_value(v)?;
        Ok(Grant { role: g.role, may_grant: g.may_grant, history: g.floor.is_none() })
    }
}

/// A commit's author and time, as the commit itself signs them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// The commit.
    pub id: CommitId,
    /// The actor it was written as, as everybody sees it. Checked only where a part of the commit is valid
    /// (`Part::valid`). It says who made this commit.
    pub author: ActorId,
    /// Who wrote it as `author`, as far as this node may see: the actor whose role on `author`'s thing was used, then
    /// who wrote as that one, and so on. Empty for whoever has no role on that thing, and where `author` is a node.
    pub behind: Vec<ActorId>,
    /// When it was written, by the author's clock: the same on every node.
    pub written: Time,
    /// When this node received it (per node).
    pub received: Time,
    /// `written` with what orders commits of one moment.
    pub(crate) ts: Ts,
}

impl Stamp {
    pub(crate) fn new(id: CommitId, author: ActorId, behind: Vec<ActorId>, ts: Ts, received: Time) -> Stamp {
        Stamp { id, author, behind, written: ts.wall_ms(), received, ts }
    }

    /// The time to show and sort by: the earlier of `written` and `received`, as an author's clock
    /// may run ahead.
    pub fn shown(&self) -> Time {
        self.written.min(self.received)
    }

    pub(crate) fn pos(&self) -> CommitPos {
        CommitPos::of(self.ts, self.id)
    }
}

fn stamp(e: &View, c: osis_engine::Creation, acting: Option<ActorId>) -> Stamp {
    Stamp::new(CommitId(c.commit), c.author, behind(e, &c.commit, acting), c.ts, c.received)
}

/// Who wrote commit `c` as its author, a step in at a time, as far as this node opened it (`Stamp::behind`), and where
/// `acting`, as that one may see: a step is seen by who reads the thing it is a role on.
pub(crate) fn behind(e: &View, c: &osis_base::CommitId, acting: Option<ActorId>) -> Vec<ActorId> {
    let first = e.inner_author(c);
    // (nobody stands for one whose signature is false)
    let steps = std::iter::successors(first.as_ref(), |m| m.inner.as_deref()).take_while(|m| m.actor != ActorId::NONE);
    steps.take_while(|m| acting.is_none_or(|a| e.readable_by(&a, &m.thing))).map(|m| m.actor).collect()
}

/// Whether `who`, this node or a client of it, made commit `c` of `author`, as whichever actor. What a client made is not
/// the node's.
pub(crate) fn made_by(e: &View, c: &osis_base::CommitId, author: ActorId, who: ActorId) -> bool {
    let mut all = behind(e, c, None);
    all.insert(0, author);
    let clients = || e.get_typed(&e.root(), &osis_schema::core_types::CLIENTS).ok().flatten().unwrap_or_default();
    all.contains(&who) && (who != e.node_actor() || all.len() < 2 || !clients().keys().any(|k| all.contains(k)))
}

pub(crate) fn ak_of<K: AspectKey>(key: &K) -> Result<Ak> {
    Ak::new(key.ak()).map_err(|_| Error::Invalid(format!("bad AK {:?}", key.ak())))
}

/// A link's value, `None` when it cannot be read here (spec/data-model.md §6): a blob of its
/// tree is not held (not fetched yet, or named by no blob) or fails verification (another
/// thing's dedup secret, bad bytes, an unknown format). The bound and local storage failures
/// stay errors.
fn read_link(e: &View, tid: &Tid, l: &osis_base::Link, at: usize, limit: usize, budget: &mut usize, bad: &mut Vec<osis_blob::Error>) -> Result<Option<Value>> {
    use osis_base::{Classified, ErrorClass};
    let too_large = Error::TooLarge { limit };
    let (x, decoded) = match e.read_large_max(tid, l, *budget, osis_base::format::MAX_VALUE_DEPTH.saturating_sub(at)) {
        Ok(x) => x,
        // past what the budget leaves of the bound: the bound is the read's
        Err(osis_engine::Error::PastBound { .. }) => return Err(too_large),
        Err(osis_engine::Error::Data(err)) if err == osis_blob::Error::Missing || err.class() != ErrorClass::Local => {
            bad.push(err);
            return Ok(None);
        }
        Err(other) => return Err(other.into()),
    };
    // the budget bounds both what the links' bytes and their decodes take (notes/decode-bounds.md)
    let n = osis_base::cbor::encoded_len(&x).max(decoded);
    *budget = budget.checked_sub(n).ok_or(too_large)?;
    Ok(Some(x))
}

/// `v`, read at depth `at`, with its links replaced; `None` when `v` itself is gone. An
/// unreadable link (`read_link`: also one whose value would read deeper than the levels left
/// where it sits, spec/data-model.md §5) is gone, and with it the list or set element, map entry
/// (struct field) or enum it is in or is; the rest stays.
fn materialize_in(e: &View, tid: &Tid, v: Value, at: usize, limit: usize, budget: &mut usize, bad: &mut Vec<osis_blob::Error>) -> Result<Option<Value>> {
    if let Value::Link(l) = v {
        return read_link(e, tid, &l, at, limit, budget, bad);
    }
    let mut m = |x: Value, by: usize| materialize_in(e, tid, x, at + by, limit, budget, bad);
    Ok(Some(match v {
        Value::List(l) => Value::List(l.into_iter().filter_map(|x| m(x, 1).transpose()).collect::<Result<_>>()?),
        Value::Set(s) => Value::Set(s.into_iter().filter_map(|x| m(x, 2).transpose()).collect::<Result<_>>()?),
        Value::Map(map) => {
            // `collect`: a link's content sorts elsewhere than the link, so an insert per key is O(n)
            let mut out = Vec::with_capacity(map.len());
            for (k, x) in map {
                if let (Some(k), Some(x)) = (m(k, 1)?, m(x, 1)?) {
                    out.push((k, x));
                }
            }
            Value::Map(out.into_iter().collect())
        }
        Value::Enum(c, Some(p)) => match m(*p, 2)? {
            Some(p) => Value::Enum(c, Some(Box::new(p))),
            None => return Ok(None),
        },
        v => v,
    }))
}

/// Replaces every link of `v` (read at depth `at`) by its value, dropping unreadable ones into
/// `bad` (`materialize_in`); fails `TooLarge` past `limit` canonical bytes, or bytes its links
/// decode to.
fn materialize(e: &View, tid: &Tid, v: Value, at: usize, limit: usize, bad: &mut Vec<osis_blob::Error>) -> Result<Option<Value>> {
    let mut budget = limit;
    let v = materialize_in(e, tid, v, at, limit, &mut budget, bad)?;
    if v.as_ref().is_some_and(|v| osis_base::cbor::encoded_len(v) > limit) {
        return Err(Error::TooLarge { limit });
    }
    Ok(v)
}

/// The levels a value at `path` sits below its aspect's root as read (spec/data-model.md §5): a
/// field, key or index step one (the array or map it reads in), a case or set element step two
/// (the tag and its array).
fn read_depth(path: &Path) -> usize {
    path.0.iter().map(|s| if matches!(s, Step::Case(_) | Step::Elem(_)) { 2 } else { 1 }).sum()
}

/// The notification for a stored value of `tid`'s `ak` that a typed read could not decode.
pub(crate) fn mismatch(tid: Tid, ak: &Ak, e: &PathError) -> Note {
    Note::mismatch(tid, format!("{ak}: type error at {}: {}", e.path, e.kind))
}

/// A typed decode of stored data (notes/api.md Typed reads): a value that does not match the
/// reader's type reads as absent and reports a `mismatch` notification. Stored data is others'
/// input; a caller cannot act on an error (the untyped read shows the value).
pub(crate) fn lenient<T>(tid: Tid, ak: &Ak, r: std::result::Result<T, PathError>, report: impl FnOnce(Note)) -> Option<T> {
    r.map_err(|e| report(mismatch(tid, ak, &e))).ok()
}

/// What a read found that the node's writer is to act on (`Inner::found`).
pub(crate) enum Found {
    /// A problem to report.
    Note(Note),
    /// A read of this aspect, or of this commit there, lacked a blob that is to come (`Engine::missed_blob`).
    Missed(Tid, Ak, Option<osis_base::CommitId>),
}

/// A node as one writer step left it, at one time: what every read reads (notes/committed-views.md).
pub(crate) struct Reader<'a> {
    pub(crate) v: View,
    /// How what is watched syncs, as of the same step.
    pub(crate) statuses: Statuses,
    found: &'a Mutex<Vec<Found>>,
    pub(crate) limit: usize,
    /// Reads as the acting actor (`Osis::act_as`): a thing it may not read answers exactly as a thing
    /// this node does not know, through every method below.
    pub(crate) acting: Option<ActorId>,
}

/// Whether `thing`'s grants are shown to `acting`, or the node itself: to a reader of it.
fn shows_grants(v: &View, acting: Option<ActorId>, thing: Tid) -> bool {
    !v.destroyed(&thing) && match acting {
        Some(a) => v.readable_by(&a, &thing),
        None => v.node_role(&thing) >= Some(osis_base::Role::Read),
    }
}

/// How a handle reads (its bound and acting actor), carried into callbacks that outlive it.
#[derive(Clone, Copy)]
pub(crate) struct ReadAs {
    pub(crate) limit: usize,
    pub(crate) acting: Option<ActorId>,
}

impl ReadAs {
    /// Whether it is shown what `t` holds: none of a thing pending on a fork, nor what the acting actor may not read.
    pub(crate) fn shows(self, e: &View, t: &Tid) -> bool {
        !e.fork_pending(t) && self.acting.is_none_or(|a| e.readable_by(&a, t))
    }

    /// A reader of `inner`'s node as `seen`.
    pub(crate) fn at(self, inner: &crate::handle::Inner, seen: Seen) -> Reader<'_> {
        Reader { v: seen.v, statuses: seen.statuses, found: &inner.found, limit: self.limit, acting: self.acting }
    }

    /// A reader of the writer's state between two writes of a hold of `inner`'s lock.
    pub(crate) fn on<'a>(self, inner: &'a crate::handle::Inner, e: &Engine) -> Result<Reader<'a>> {
        Ok(self.at(inner, Seen { v: e.view()?, statuses: Statuses::default() }))
    }

    /// Reads with `f` what `db`'s node last published, waiting for no writer.
    pub(crate) fn read<R>(self, db: &Reads, f: impl FnOnce(&mut Reader<'_>) -> Result<R>) -> Result<R> {
        let r = f(&mut self.at(&db.inner, db.shown()?));
        db.tell_found();
        r
    }
}

impl Reader<'_> {
    /// Reports `n` (`Found`).
    fn notify(&self, n: Note) {
        lock(self.found).push(Found::Note(n));
    }

    /// Whether the acting actor may not read `t` (never without one).
    pub(crate) fn hidden(&self, t: Tid) -> bool {
        self.acting.is_some_and(|a| !self.v.readable_by(&a, &t))
    }

    /// `Pending` where this node holds `tid` pending on a fork: it reads nothing of it (spec/validity.md §5.4).
    pub(crate) fn pending(&self, tid: Tid) -> Result<()> {
        if self.v.fork_pending(&tid) { Err(Error::Pending { tid }) } else { Ok(()) }
    }

    /// Whether `tid`'s `ak` reads as absent here: a thing hidden from the acting actor, or a
    /// grants (`roles.0`) not shown here (`shows_grants`).
    fn unshown(&self, tid: Tid, ak: &Ak) -> bool {
        self.hidden(tid) || ak.as_str() == "roles.0" && !self.shows_grants(tid)
    }

    /// The stored value of `tid` (its tid returned too), large values still links.
    pub(crate) fn raw(&mut self, tid: Tid, ak: &Ak) -> Result<(Tid, Option<Value>)> {
        self.pending(tid)?;
        if self.unshown(tid, ak) {
            return Ok((tid, None));
        }
        Ok((tid, self.v.get_within(&tid, ak, Some(self.limit))?))
    }

    /// `v` (of `tid`'s `ak`) materialized up to the bound; an unreadable link reads as absent at
    /// its position with an `unreadable` notification (spec/data-model.md §6), `None` when it is
    /// `v` itself or the enum `v` is. A blob not held is noted: its arrival re-delivers the aspect
    /// to watches (`Engine::missed_blob`).
    fn materialize(&mut self, tid: &Tid, ak: &Ak, v: Value, path: &Path) -> Result<Option<Value>> {
        let mut bad = Vec::new();
        let v = materialize(&self.v, tid, v, read_depth(path), self.limit, &mut bad)?;
        if bad.contains(&osis_blob::Error::Missing) {
            lock(self.found).push(Found::Missed(*tid, ak.clone(), None));
        }
        if !bad.is_empty() {
            // each kind of failure once: the detail stays small however many links fail
            let why = bad.iter().map(|e| e.to_string()).collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>().join("; ");
            self.notify(Note::unreadable(*tid, format!("{ak}: {} link(s) read as absent: {why}", bad.len())));
        }
        Ok(v)
    }

    /// `v` (the body of `id`'s part on `tid`'s `ak`) with its links replaced, up to `limit`
    /// bytes; any unreadable link fails it whole. A blob not held is noted: its arrival tells the
    /// commit to its listeners again (`Engine::missed_blob`).
    pub(crate) fn materialized(&mut self, tid: &Tid, ak: &Ak, id: osis_base::CommitId, v: Value, limit: usize) -> Result<Value> {
        let mut bad = Vec::new();
        let v = materialize(&self.v, tid, v, 0, limit, &mut bad)?;
        if bad.contains(&osis_blob::Error::Missing) {
            lock(self.found).push(Found::Missed(*tid, ak.clone(), Some(id)));
        }
        match (bad.into_iter().next(), v) {
            (None, Some(v)) => Ok(v),
            (err, _) => Err(Error::Invalid(err.map_or_else(|| "unreadable link".into(), |e| e.to_string()))),
        }
    }

    /// The whole value of an aspect, untyped, materialized up to the bound.
    pub fn value(&mut self, tid: Tid, ak: &Ak) -> Result<Option<Value>> {
        let (tid, v) = self.raw(tid, ak)?;
        Ok(match v {
            Some(v) => self.materialize(&tid, ak, v, &Path::root())?,
            None => None,
        })
    }

    /// A typed read: `None` when absent, and when the stored value
    /// does not match the key's type (a `mismatch` notification).
    pub fn get<K: AspectKey>(&mut self, tid: Tid, key: &K) -> Result<Option<K::T>> {
        let ak = ak_of(key)?;
        let (t, Some(raw)) = self.raw(tid, &ak)? else { return Ok(None) };
        let v = match (key.schema(), key.ty()) {
            (Some(s), Some(ty)) => match self.materialize_typed(t, &ak, s, raw, ty, false, &Path::root())? {
                Some(v) => v,
                None => return Ok(None),
            },
            _ => match self.materialize(&t, &ak, raw, &Path::root())? {
                Some(v) => v,
                None => return Ok(None),
            },
        };
        Ok(lenient(t, &ak, key.decode(&v), |d| self.notify(d)))
    }

    /// `v`, of `tid`'s `ak` at `path` (type `ty`, `atomic` inside a set element or map key),
    /// materialized; `None` with a `mismatch` notification when it holds a link where the type takes
    /// none (spec/data-model.md §6): a mismatch like any other, never fetched. An unreadable link
    /// where the type takes one reads as absent at its position (`materialize`).
    #[allow(clippy::too_many_arguments)]
    fn materialize_typed(&mut self, tid: Tid, ak: &Ak, s: &Schema, v: Value, ty: &Type, atomic: bool, path: &Path) -> Result<Option<Value>> {
        if misplaced_link(s, &v, ty, atomic) {
            self.notify(mismatch(tid, ak, &PathError::new(path.clone(), PathErrorKind::Mismatch { expected: "no link here" })));
            return Ok(None);
        }
        self.materialize(&tid, ak, v, path)
    }

    /// The stored value at `path` inside `tid`'s `ak`, large values still links: only that
    /// position is read (a set element's step reads the set it is in).
    pub(crate) fn raw_at(&mut self, tid: Tid, ak: &Ak, path: &Path) -> Result<Option<Value>> {
        let cut = path.0.iter().position(|s| matches!(s, Step::Elem(_))).unwrap_or(path.0.len());
        let (to, rest) = path.0.split_at(cut);
        let rest = Path(rest.to_vec());
        if to.is_empty() {
            let (_, v) = self.raw(tid, ak)?;
            return Ok(v.and_then(|v| value_at(&v, &rest).cloned()));
        }
        self.pending(tid)?;
        if self.unshown(tid, ak) {
            return Ok(None);
        }
        let v = self.v.get_at_within(&tid, ak, &crate::write::segs(&Path(to.to_vec()))?, Some(self.limit))?;
        Ok(v.and_then(|v| value_at(&v, &rest).cloned()))
    }

    /// The value at `path` inside an aspect (typed projection through the key's schema when it
    /// has one); `None` when the path leads nowhere or the value there does not match the
    /// schema (a `mismatch` notification). A path the schema does not have fails `Type`. Only
    /// that position is read and materialized.
    pub fn get_path<K: AspectKey>(&mut self, tid: Tid, key: &K, path: &Path) -> Result<Option<Value>> {
        let ak = ak_of(key)?;
        let (Some(s), Some(ty)) = (key.schema(), key.ty()) else {
            let Some(sub) = self.raw_at(tid, &ak, path)? else { return Ok(None) };
            return self.materialize(&tid, &ak, sub, path);
        };
        let (t, atomic) = type_at(s, ty, path)?;
        if let Some(sub) = self.raw_at(tid, &ak, path)? {
            let Some(sub) = self.materialize_typed(tid, &ak, s, sub, &t, atomic, path)? else { return Ok(None) };
            return Ok(lenient(tid, &ak, typed_read(s, &sub, &t), |d| self.notify(d)));
        }
        // an absent struct field reads as its default (spec/versioning.md §5): project the parent
        let Some((Step::Field(id), parent)) = path.0.split_last() else { return Ok(None) };
        let parent = Path(parent.to_vec());
        let Some(sub) = self.raw_at(tid, &ak, &parent)? else { return Ok(None) };
        let (pt, atomic) = type_at(s, ty, &parent)?;
        let Some(sub) = self.materialize_typed(tid, &ak, s, sub, &pt, atomic, &parent)? else { return Ok(None) };
        let Some(projected) = lenient(tid, &ak, typed_read(s, &sub, &pt), |d| self.notify(d)) else { return Ok(None) };
        Ok(value_at(&projected, &Path(vec![Step::Field(*id)])).cloned())
    }

    /// AKs present on the thing; `TooLarge` when telling a state's presence would hold past the bound.
    pub fn aspects(&mut self, tid: Tid) -> Result<Vec<Ak>> {
        self.pending(tid)?;
        if self.hidden(tid) {
            return Ok(Vec::new());
        }
        Ok(self.v.aspects_within(&tid, Some(self.limit))?)
    }

    /// `Reads::actors`.
    pub(crate) fn actors(&mut self, thing: Tid) -> Result<std::collections::BTreeSet<ActorId>> {
        self.pending(thing)?;
        Ok(if self.shows_grants(thing) { self.v.actors_of(&thing) } else { Default::default() })
    }

    /// Whether `thing`'s grants are shown here: to a reader of it.
    pub(crate) fn shows_grants(&self, thing: Tid) -> bool {
        shows_grants(&self.v, self.acting, thing)
    }

    /// `Reads::role_on`: the acting actor's when there is one.
    pub fn role_on(&mut self, tid: Tid) -> Result<Option<Role>> {
        self.pending(tid)?;
        let role = match self.acting {
            Some(a) => self.v.acting_role(&a, &tid).filter(|_| !self.hidden(tid)),
            None => self.v.role_on(&tid),
        };
        Ok(self.v.usable_role(&tid, role))
    }

    /// Whether the thing's creation is held: what a write or grant needs.
    pub(crate) fn has_record(&self, tid: Tid) -> bool {
        !self.hidden(tid) && self.v.knows(&tid)
    }

    /// `Reads::created`; `None` too where only a snapshot carrying its `created.0` is here.
    pub fn created(&self, tid: Tid) -> Result<Option<Stamp>> {
        self.pending(tid)?;
        if self.hidden(tid) || self.v.destroyed(&tid) {
            return Ok(None);
        }
        Ok(self.v.creation(&tid).map(|c| stamp(&self.v, c, self.acting)))
    }

}

impl Reads {
    /// How this handle reads.
    pub(crate) fn read_as(&self) -> ReadAs {
        ReadAs { limit: self.inner.limit, acting: self.acting }
    }

    /// Runs `f` on this process's engine (callers pick the source first).
    pub(crate) fn read_local<R>(&self, f: impl FnOnce(&mut Reader<'_>) -> Result<R>) -> Result<R> {
        drop(osis_base::costs::span("read: engine"));
        self.read_as().read(self, f)
    }

    /// An aspect, for reads (`None` when absent or the thing is unknown), paths and callbacks.
    pub fn at<K: AspectKey>(&self, tid: Tid, key: K) -> AspectRef<'_, K> {
        AspectRef { db: self, tid, key }
    }

    /// The aspects that read as present on the thing, core ones included (`created.0`). A register
    /// whose live write was purged reads absent, and is not listed.
    pub fn aspects(&self, tid: Tid) -> Result<Vec<Ak>> {
        self.thing_read(tid, "aspects", crate::port::method::ASPECTS, move |r| r.aspects(tid))
    }

    /// A read of thing `tid` (`what`): through method row `method` on a thin client, else
    /// `read` here.
    pub(crate) fn thing_read<R: crate::port::codec::Form + std::fmt::Debug + 'static>(&self, tid: Tid, what: &'static str, method: u64, read: impl Fn(&mut Reader<'_>) -> Result<R> + Send + Sync + 'static) -> Result<R> {
        if !self.has_store() {
            return self.forward(method, (tid,));
        }
        self.read_answer(|| thing_key(what, tid), digest, read)
    }

    /// The value at `path` of `tid`'s `key` at the node at `at`: read there untyped, projected
    /// here through the key's schema (typing is the client's), as `Reader::get_path` reads it.
    pub(crate) fn remote_path<K: AspectKey>(&self, tid: Tid, key: &K, path: &Path) -> Result<Option<Value>> {
        let ak = ak_of(key)?;
        let (Some(s), Some(ty)) = (key.schema(), key.ty()) else { return self.untyped(tid, &ak, path) };
        type_at(s, ty, path)?;
        let (from, field) = remote_path_parts(s, ty, path);
        let Some(v) = self.untyped(tid, &ak, &from)? else { return Ok(None) };
        Ok(project(s, ty, &from, field, tid, &ak, &v))
    }

    /// This node's role on `tid` now (`None`: no access). A write or admin role reads as
    /// read while this node cannot write the thing yet: how the thing keeps its history can arrive
    /// after the role, and a write before then fails `Permission`.
    pub fn role_on(&self, tid: Tid) -> Result<Option<Role>> {
        self.thing_read(tid, "role_on", crate::port::method::ROLE_ON, move |r| r.role_on(tid))
    }

    pub(crate) fn has_record(&self, tid: Tid) -> bool {
        self.read_local(|r| Ok(r.has_record(tid))).unwrap_or(false)
    }

    /// When the thing was created: the oldest valid commit carrying its creation; `None` while it
    /// is unknown here, or once it was destroyed (`Osis::destroy`, an expiry).
    pub fn created(&self, tid: Tid) -> Result<Option<Stamp>> {
        self.thing_read(tid, "created", crate::port::method::CREATED, move |r| r.created(tid))
    }

}

/// Where a thin client's typed path read reads: the path, or for a struct field its struct
/// (an absent field reads as its default, spec/versioning.md §5), and the field.
fn remote_path_parts(s: &Schema, ty: &Type, path: &Path) -> (Path, Option<u64>) {
    match path.0.split_last() {
        Some((Step::Field(f), parent)) if type_at(s, ty, &Path(parent.to_vec())).is_ok() => (Path(parent.to_vec()), Some(*f)),
        _ => (path.clone(), None),
    }
}

/// `v`, read untyped at `from` (`remote_path_parts`), projected through the schema, then its
/// `field`; `None` when it does not match (no notification here: the node holds the data).
fn project(s: &Schema, ty: &Type, from: &Path, field: Option<u64>, tid: Tid, ak: &Ak, v: &Value) -> Option<Value> {
    let (t, _) = type_at(s, ty, from).ok()?;
    let p = lenient(tid, ak, typed_read(s, v, &t), |_| {})?;
    match field {
        Some(f) => value_at(&p, &Path(vec![Step::Field(f)])).cloned(),
        None => Some(p),
    }
}

/// A read of thing `t` named `what`, in a reading.
pub(crate) fn thing_key(what: &str, t: Tid) -> String {
    format!("{what} {t}")
}

/// A value read's address in a reading.
pub(crate) fn value_key(tid: Tid, ak: &Ak, path: &Path) -> String {
    format!("value {tid} {ak} {path:?}")
}

/// An aspect of a thing: a value aspect's reads and path reads, a signal's fires.
pub struct AspectRef<'d, K> {
    pub(crate) db: &'d Reads,
    pub(crate) tid: Tid,
    pub(crate) key: K,
}

impl<'d, K: ValueKey> AspectRef<'d, K> {
    /// The value now; `None` when it is absent or does not read as the key's type.
    pub fn get(&self) -> Result<Option<K::T>> {
        let (db, tid, ak) = (self.db, self.tid, ak_of(&self.key)?);
        if db.has_store() && db.reading.is_none() {
            return db.read_local(|r| r.get(tid, &self.key));
        }
        let v = db.untyped(tid, &ak, &Path::root())?;
        Ok(v.and_then(|x| lenient(tid, &ak, self.key.decode(&x), |d| if db.has_store() { db.note(d) })))
    }

    /// A position inside the value.
    pub fn path(&self, path: Path) -> PathRef<'_, 'd, K> {
        PathRef { a: self, path }
    }
}

impl Reads {
    /// The value at `path` of an aspect as it is stored, whatever its type.
    pub(crate) fn untyped(&self, tid: Tid, ak: &Ak, path: &Path) -> Result<Option<Value>> {
        if !self.has_store() {
            return self.forward(crate::port::method::GET, (tid, ak.clone(), path.clone()));
        }
        let (key, at) = (crate::DynamicAspectKey::untyped(ak.clone()), path.clone());
        self.read_answer(|| value_key(tid, ak, path), value_digest, move |r| if at.0.is_empty() { r.value(tid, &key.ak) } else { r.get_path(tid, &key, &at) })
    }
}

/// A position inside an aspect's value.
pub struct PathRef<'a, 'd, K> {
    a: &'a AspectRef<'d, K>,
    path: Path,
}

impl<'d, K: ValueKey> PathRef<'_, 'd, K> {
    /// What this reads: handle, thing, key, path.
    pub(crate) fn read_parts(&self) -> (&'d Reads, Tid, &K, &Path) {
        (self.a.db, self.a.tid, &self.a.key, &self.path)
    }
}

impl<K: ValueKey + Clone + Send + 'static> PathRef<'_, '_, K> {
    /// The untyped value at the path (typed projection when the key has a schema).
    fn value(&self) -> Result<Option<Value>> {
        let (db, tid, ak) = (self.a.db, self.a.tid, ak_of(&self.a.key)?);
        if !db.has_store() {
            return db.remote_path(tid, &self.a.key, &self.path);
        }
        if db.reading.is_none() {
            return db.read_local(|r| r.get_path(tid, &self.a.key, &self.path));
        }
        let (path, k) = (self.path.clone(), Mutex::new(self.a.key.clone()));
        db.read_answer(|| value_key(tid, &ak, &self.path), value_digest, move |r| r.get_path(tid, &*lock(&k), &path))
    }

    /// The value at the path as `U`; one bad element of a large collection reads as absent
    /// alone (a `mismatch` notification).
    pub fn get<U: Codec>(&self) -> Result<Option<U>> {
        let Some(v) = self.value()? else { return Ok(None) };
        let db = self.a.db;
        let ak = ak_of(&self.a.key)?;
        Ok(lenient(self.a.tid, &ak, U::from_value(&v), |d| db.note(d)))
    }
}
