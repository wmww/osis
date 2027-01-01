//! Writes (notes/api.md Writes): a `Write` becomes one atomic commit over every touched thing, of
//! any size, or fails before anything applies, naming what cannot share a commit (spec/history.md
//! §3, spec/history.md §9; `Engine::write`). `set` makes a value equal (structural diff, spec/crdt.md §9), `edit`
//! writes only what changed between what the app showed and what the user produced, each at an aspect
//! or a position inside it. Roles are checked locally before signing.
//!
//! A `Write` records its API ops in wire-ready form (`WriteOp`, notes/client-port.md §1), checking
//! each as it is recorded; `commit` builds the engine `Mutation` from them under the lock.

use crate::error::{Error, Result};
use crate::handle::Osis;
use crate::read::{Reader, ak_of};
use osis_base::{ActorId, Ak, CreationRecord, Tid, Value, Time};
use osis_commit::PurgeItem;
use osis_crdt::{AnyView, Op, PathOp, PathSeg, diff_values};
use crate::commit_id::CommitId;
use osis_engine::Mutation;
use osis_engine::undo::Reverted;
use osis_schema::{Aspect, Codec, Key, Path, PathError, PurgeBy, RawKey, Schema, SchemaRef, Signal, Step, Type, type_at, validate_write};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// What `WriteAt::purge` drops, for everyone. Each write goes only where the writer may purge
/// it (its purge-by; admins always may).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purge {
    /// The aspect's whole history, and the aspect with it: it reads as absent.
    All,
    /// One commit's write. Its part stays listed as `Body::Purged` where it would be. If it is what the aspect
    /// reads now the value goes with it: `set` in the same commit to keep a value. A signal's fire
    /// goes with every replacement of it held here (`replace`): a replacement written meanwhile
    /// elsewhere, or later, still shows. A commit unknown here is refused (`Invalid`): this node
    /// holds nothing of that commit (never received, or forgotten once nothing of it was left).
    Commit(CommitId),
}

/// One API op of a write in wire-ready form: tids resolved, aspects by index into the write's
/// key table (`Write::keys`), values untyped and validated.
#[derive(Clone, Debug)]
pub(crate) enum WriteOp {
    /// A new thing; its record fixes its tid.
    Create(CreationRecord),
    /// Takes a commit back; the one op of its write.
    Revert(CommitId),
    /// An op at a path of a value aspect (whole-value ops at the root).
    Path { tid: Tid, key: u32, op: PathOp },
    /// A fire of a signal with `v`, replacing fire `replaces`.
    Fire { tid: Tid, key: u32, v: Value, replaces: Option<osis_base::CommitId> },
    /// The aspect's delta in this write is purgeable by `by`.
    PurgeBy { tid: Tid, key: u32, by: PurgeBy },
    /// When the aspect's delta in this write expires (`None`: never).
    Ends { tid: Tid, key: u32, at: Option<Time> },
    /// Whether the aspect's delta in this write is purged once replaced.
    PurgeOnReplace { tid: Tid, key: u32, on: bool },
    /// Purges the aspect's history, removing a value aspect.
    Purge { tid: Tid, key: u32 },
    /// Purges one commit's deltas on the aspect.
    PurgeCommit { tid: Tid, key: u32, commit: osis_base::CommitId },
}

/// A write as the client port carries it: as whom, its schemas, its aspects each with the index of its schema, its ops.
type Sent = (Option<ActorId>, Vec<Value>, Vec<(Ak, Option<usize>)>, Vec<WriteOp>);

/// Writes that become one commit (two: below), all or nothing. Reads meanwhile do not see them. What cannot share
/// a commit fails `commit` with `Invalid`, naming what clashed; writing it as several commits is up
/// to the app:
/// - A commit is by one actor (`act_as`). What this node may write only as different ones goes in a write for each: what is
///   meant for its other nodes, say, and what the person they are shares. Its own node root is no part of this: what is
///   written there goes beside the rest as whoever that is by.
/// - A commit is durable or ephemeral (keys marked `+`; a purge is durable whatever it names), and
///   an ephemeral signal (keys marked `+~`) is a commit of its own. A new thing is durable, so ephemeral writes on it go in a later commit.
///
/// This is judged on what the ops ask, not on what they turn out to write: a `set` of the value
/// already there still counts.
///
/// Dropped uncommitted, its writes are lost, and forgetting to commit is a lint:
/// ```compile_fail
/// #![deny(unused_must_use)]
/// let db = osis::Osis::create(osis::Store::Memory(osis::MemStore::new()), osis::Config::default()).unwrap();
/// db.write();
/// ```
#[must_use = "a Write does nothing until commit()"]
pub struct Write<'d> {
    db: &'d Osis,
    ops: Vec<WriteOp>,
    /// The aspect keys the ops name, each once per (AK, schema).
    keys: Vec<Aspect<Value>>,
    /// `keys` by AK and the address of the writer's schema (0: untyped).
    key_ix: BTreeMap<(Ak, usize), u32>,
    acts_as: Option<ActorId>,
    created: Vec<Tid>,
    /// Why a chained modifier (`purge_by`, `ends`, `purge_on_replace`) could not be recorded: `commit` fails
    /// with it.
    refused: Option<Error>,
}

impl Osis {
    /// A new write.
    pub fn write(&self) -> Write<'_> {
        Write { db: self, ops: Vec::new(), keys: Vec::new(), key_ix: BTreeMap::new(), acts_as: None, created: Vec::new(), refused: None }
    }

    /// Destroys `tid` for everyone: every node drops the thing, whole, and ignores what is written on it later.
    /// It cannot be undone. What its actors wrote stands, and they act no more. Only an admin of the thing may destroy it (`Permission`
    /// otherwise); a thing destroys itself. A thing created with an expiry is destroyed the same way then.
    pub fn destroy(&self, tid: Tid) -> Result<()> {
        if !self.has_store() {
            return self.forward(crate::port::method::DESTROY, (tid,));
        }
        let ra = self.read_as();
        self.locked(|l| {
            let e = l.engine();
            if e.core.created(&tid).is_none() || ra.acting.is_some() && ra.on(&self.inner, e)?.hidden(tid) {
                return Err(Error::UnknownThing { tid });
            }
            let mut m = Mutation::new();
            m.destroy(tid)?;
            if let Some(a) = ra.acting {
                m.confine(a);
            }
            e.write(m)?;
            Ok(())
        })
    }
}

/// Why no op may name `ak`: the engine and the sharing calls write it (`engine_written`).
fn not_writable(ak: &str) -> Option<String> {
    osis_schema::core_types::engine_written(ak).then(|| format!("{ak} is written only by the engine or the sharing calls"))
}

/// `err` of a write of `things`, as `named` where given, as its caller is told: where the node may write each thing but no one
/// actor may write all, as whom it writes which. `created`: the new things, each with its mint admin.
fn told(e: &osis_engine::Engine, err: osis_engine::Error, named: Option<ActorId>, things: &[Tid], created: &[(Tid, ActorId)]) -> Error {
    if !matches!(err, osis_engine::Error::Permission { .. }) {
        return err.into();
    }
    if let Some(by) = named {
        return match created.iter().find(|c| c.1 != by) {
            Some((t, a)) => Error::Invalid(format!("{t} is made with {a} as its admin, so this write is by that one and not by {by}")),
            None => err.into(),
        };
    }
    let mut by: BTreeMap<ActorId, Vec<String>> = BTreeMap::new();
    for t in things.iter().filter(|t| **t != e.root()) {
        let Some(a) = e.writes_as(t) else { return err.into() };
        by.entry(a).or_default().push(t.to_string());
    }
    for (t, a) in created {
        by.entry(*a).or_default().push(t.to_string());
    }
    if by.len() < 2 {
        return err.into();
    }
    let each: Vec<String> = by.into_iter().map(|(a, ts)| format!("{} as {a}", ts.join(", "))).collect();
    Error::Invalid(format!("no one actor may make all of this write, and a commit is by one. Make a write for each: {}", each.join("; ")))
}

pub(crate) fn segs(p: &Path) -> Result<Vec<PathSeg>> {
    p.0.iter()
        .map(|s| match s {
            Step::Field(id) => Ok(PathSeg::Field(*id)),
            Step::Case(id) => Ok(PathSeg::Case(*id)),
            Step::Key(k) => Ok(PathSeg::Key(k.clone())),
            Step::Index(i) => Ok(PathSeg::Index(*i)),
            Step::Elem(_) => Err(Error::Invalid("a set element is atomic: no path into it".into())),
        })
        .collect()
}

/// `Invalid` unless `id` is a commit here of which `acting`, where there is one, reads something: said before anything else of
/// it is.
fn known(e: &osis_engine::Engine, acting: Option<ActorId>, id: CommitId) -> Result<()> {
    let known = e.header(&id.0).is_some_and(|h| acting.is_none_or(|a| h.aspects.iter().any(|x| e.readable_by(&a, &x.tid))));
    if known { Ok(()) } else { Err(Error::Invalid("unknown commit".into())) }
}

/// `Invalid` unless `at` is after `now`.
fn future(now: Time, at: Time) -> Result<()> {
    if at <= now { Err(Error::Invalid(format!("the end {} is not in the future", at.0))) } else { Ok(()) }
}

impl<'d> Write<'d> {
    /// The handle this write commits on (`internals::Held`).
    pub(crate) fn db(&self) -> &'d Osis {
        self.db
    }

    /// Writes as `actor`, whom others then see as the author; this node has to be it, or have write on the thing it is
    /// the actor of. Without it, the write is by whichever actor may make all of it: with the best role, then with the
    /// fewest others between it and this node.
    pub fn act_as(&mut self, actor: ActorId) -> &mut Self {
        self.acts_as = Some(actor);
        self
    }

    /// The things the ops name: where the write goes.
    pub(crate) fn things(&self) -> Vec<Tid> {
        let mut ts: Vec<Tid> = self
            .ops
            .iter()
            .filter_map(|o| Some(match o {
                WriteOp::Create(r) => r.tid(),
                WriteOp::Revert(_) => return None,
                WriteOp::Path { tid, .. } | WriteOp::Fire { tid, .. } | WriteOp::PurgeBy { tid, .. } | WriteOp::Ends { tid, .. } | WriteOp::PurgeOnReplace { tid, .. } | WriteOp::Purge { tid, .. } | WriteOp::PurgeCommit { tid, .. } => *tid,
            }))
            .filter(|t| !self.created.contains(t))
            .collect();
        ts.sort();
        ts.dedup();
        ts
    }

    /// Per thing written, the targets of the strongs its ops write (spec/sync-set.md §2 Not
    /// carried): O(the ops' values).
    fn strongs_written(&self) -> BTreeMap<Tid, BTreeSet<Tid>> {
        let mut out: BTreeMap<Tid, BTreeSet<Tid>> = BTreeMap::new();
        for o in &self.ops {
            let (tid, vals): (Tid, Vec<&Value>) = match o {
                WriteOp::Path { tid, op, .. } => {
                    let mut v: Vec<&Value> = op.path.iter().filter_map(|s| if let PathSeg::Key(k) = s { Some(k) } else { None }).collect();
                    match &op.op {
                        Op::Set(x) | Op::Add(x) | Op::Inc(x) | Op::Edit { new: x, .. } => v.push(x),
                        Op::Insert { items, .. } | Op::InsertAfter { items, .. } => v.extend(items),
                        _ => {}
                    }
                    (*tid, v)
                }
                WriteOp::Fire { tid, v, .. } => (*tid, vec![v]),
                _ => continue,
            };
            for v in vals {
                osis_engine::strongs_in(v, out.entry(tid).or_default());
            }
        }
        out.retain(|_, t| !t.is_empty());
        out
    }

    /// The write as the client port carries it (`WRITE`, notes/client-port.md §2): `[Opt(actor), [schema*], [[ak, Opt(schema
    /// index)]*], [op*]]`, the nonce put before it as it is sent. Of a schema, what its keys of this write need.
    fn wire(self) -> Vec<Value> {
        use crate::port::codec::Form;
        let mut by: Vec<(&Schema, BTreeSet<&str>)> = Vec::new();
        let mut aks: Vec<(Ak, Option<usize>)> = Vec::with_capacity(self.keys.len());
        for k in &self.keys {
            // (a core aspect's is the node's own)
            let s = k.schema().filter(|_| !osis_schema::core_types::is_core_key(k.as_str()));
            let at = s.map(|s| by.iter().position(|x| std::ptr::eq(x.0, s)).unwrap_or_else(|| {
                by.push((s, BTreeSet::new()));
                by.len() - 1
            }));
            if let Some((_, of)) = at.and_then(|i| by.get_mut(i)) {
                of.insert(k.as_str());
            }
            aks.push((k.name(), at));
        }
        let schemas: Vec<Value> = by.into_iter().map(|(s, of)| s.only(&of).to_value()).collect();
        vec![self.acts_as.to_wire(), schemas.to_wire(), aks.to_wire(), self.ops.to_wire()]
    }

    /// The write a client port's `WRITE` carries (`wire`), on `db`; refused past `MAX_WRITE_OPS` ops, or aspects.
    pub(crate) fn from_wire(db: &'d Osis, args: Vec<Value>) -> Result<Write<'d>> {
        use crate::port::codec::Form;
        let (acts_as, schemas, aks, ops): Sent = Form::from_wire(Value::List(args))?;
        if ops.len().max(aks.len()).max(schemas.len()) > crate::port::MAX_WRITE_OPS {
            return Err(Error::Invalid(format!("a write through a connection has at most {} ops", crate::port::MAX_WRITE_OPS)));
        }
        let schemas: Vec<SchemaRef> = schemas.iter().map(|v| {
            let s = osis_schema::Schema::from_value(v).map_err(|e| Error::Invalid(format!("the write's schema: {e}")))?;
            Ok(SchemaRef::Shared(std::sync::Arc::new(s)))
        }).collect::<Result<_>>()?;
        let mut w = db.write();
        w.acts_as = acts_as;
        for (a, of) in aks {
            let schema = match of {
                _ if osis_schema::core_types::is_core_key(a.as_str()) => Some(SchemaRef::Static(&osis_schema::CORE)),
                Some(i) => Some(schemas.get(i).filter(|s| s.aspects.contains_key(a.as_str())).ok_or_else(|| Error::Invalid(format!("{a}: no schema of this write declares it")))?.clone()),
                None => None,
            };
            w.keys.push(Aspect::read(a, schema));
        }
        for o in ops {
            if let WriteOp::Create(r) = &o {
                w.created.push(r.tid());
            }
            w.ops.push(o);
        }
        Ok(w)
    }

    /// The index of `key` (AK `ak`) in the key table: one entry, and one copy of its schema,
    /// per (AK, schema) of the write. A schema is told apart by address: keys borrow theirs
    /// from a static or an `Arc` the table shares, so the address is not reused meanwhile.
    fn intern<K: Key>(&mut self, ak: Ak, key: &K) -> u32 {
        let at = key.schema().map_or(0, |s: &Schema| std::ptr::from_ref(s).addr());
        let id = (ak, at);
        if let Some(i) = self.key_ix.get(&id) {
            return *i;
        }
        let i = u32::try_from(self.keys.len()).unwrap_or(u32::MAX);
        self.keys.push(Aspect::read(id.0.clone(), key.shared_schema()));
        self.key_ix.insert(id, i);
        i
    }

    /// A new thing with admin `admin` (its mint admin), stored with this commit: an actor this node writes as
    /// (`NotActing` at commit otherwise), `author()` or that of a thing it has write on (`actors`). The write is by that
    /// actor. The mint admin is an ordinary admin, removable like any
    /// other.
    ///
    /// With `ends` the thing ends then, whole and with everything written on it, at every node,
    /// and nothing can keep it longer: the end is part of what makes its tid. `Invalid` when the
    /// time is not in the future.
    ///
    /// Whoever reads the thing `admin` is the actor of reads it, and until it is first
    /// shared directly it may be up to ten times lighter to make and sync than one shared directly.
    /// A thin client's own actor goes with the client, so it is refused as admin (`Invalid` at commit).
    ///
    /// The same write must hold it: a strong to it from a thing this node holds, its node root
    /// among them (in its `core::HOLDS`), else the commit is `Invalid`. It syncs with
    /// what holds it.
    pub fn create(&mut self, admin: ActorId, ends: Option<Time>) -> Result<Tid> {
        let rec = self.db.engine(|e| {
            ends.map_or(Ok(()), |t| future(e.wall(), t))?;
            Ok::<_, Error>(e.thing_record(admin, ends))
        })?;
        let t = rec.tid();
        self.ops.push(WriteOp::Create(rec));
        self.created.push(t);
        Ok(t)
    }

    /// One aspect of a thing, to write there.
    pub fn at<K: Key>(&mut self, thing: Tid, key: K) -> WriteAt<'_, 'd, K> {
        let ix = match ak_of(&key) {
            Err(e) => Err(e),
            Ok(ak) => match not_writable(ak.as_str()) {
                Some(why) => Err(Error::Invalid(why)),
                None => Ok(self.intern(ak, &key)),
            },
        };
        WriteAt { w: self, tid: thing, ix, path: Path::root(), _k: std::marker::PhantomData }
    }

    /// Takes commit `id`, anyone's, back: each aspect it wrote reads again as it did before, where nothing else changed it
    /// since. A revert is a commit like any other, so a revert can be reverted, which makes the change again. It is a commit
    /// by itself: beside anything else in this write it is `Invalid`.
    ///
    /// Fails `NotUndoable` at once where `id` cannot be reverted, whole: a write made for that and dropped tells whether it
    /// can. Only from history is anything written back, so what it wrote, and what that replaced, has to be in the history
    /// its things keep (`core::RETENTION`).
    pub fn revert(&mut self, id: CommitId) -> Result<()> {
        if self.db.has_store() {
            let acting = self.db.acting;
            let writes: bool = self.db.locked(|l| {
                let e = l.engine();
                known(e, acting, id)?;
                Ok::<_, Error>(match acting {
                    Some(a) => e.check_revertible_as(id.0, a)?,
                    None => e.check_revertible(&id.0)?,
                })
            })?;
            if !writes {
                return Err(Error::NotUndoable);
            }
        } else {
            let () = self.db.forward(crate::port::method::REVERT, (id,))?;
        }
        self.ops.push(WriteOp::Revert(id));
        Ok(())
    }

    /// Writes every op as one commit (two for what `Write` names), whose ID this gives; `None` when nothing
    /// changes. Fails before anything applies
    /// with `Permission`, `UnknownThing`, or `Invalid` (also when the ops cannot share a commit:
    /// `Write`, or past 1024 ops on a thin client); `OutcomeUnknown`, only on a thin client,
    /// may have applied: read before repeating it.
    pub fn commit(self) -> Result<Option<CommitId>> {
        if let Some(e) = self.refused {
            return Err(e);
        }
        let db = self.db;
        if !db.has_store() {
            return db.remote_write(crate::port::method::WRITE, self.wire());
        }
        let ra = db.read_as();
        db.locked(|l| {
            let e = l.engine();
            if let Some(id) = self.ops.iter().find_map(|o| if let WriteOp::Revert(c) = o { Some(*c) } else { None }) {
                if self.ops.len() > 1 {
                    return Err(Error::Invalid("a revert is a commit by itself: make a write for each".into()));
                }
                known(e, ra.acting, id)?;
                let r = match ra.acting {
                    Some(a) => e.revert_as(id.0, a)?,
                    None => e.revert_commit(id.0, self.acts_as)?,
                };
                return match r {
                    Reverted::Written(w) => Ok(Some(CommitId(w.id))),
                    Reverted::Superseded | Reverted::NotKept => Err(Error::NotUndoable),
                };
            }
            // what the acting actor may not read is a thing this node does not know, writes
            // included (spec/wire.md §11.2): no Permission tells it apart
            if ra.acting.is_some() {
                let r = ra.on(&db.inner, e)?;
                if let Some(t) = self.things().into_iter().find(|t| r.hidden(*t)) {
                    return Err(Error::UnknownThing { tid: t });
                }
            }
            let (named, things) = (self.acts_as, self.things());
            let created: Vec<(Tid, ActorId)> = self.ops.iter().filter_map(|o| if let WriteOp::Create(r) = o { Some((r.tid(), r.admin)) } else { None }).collect();
            let strongs = self.strongs_written();
            let mut m = self.build(&ra.on(&db.inner, e)?)?;
            // whatever thing the write names, an acting handle's write is the acting actor's alone
            if let Some(a) = ra.acting {
                m.confine(a);
            }
            // a client hears nothing of whom the node writes as
            let written = e.write(m).map_err(|err| if ra.acting.is_some() { err.into() } else { told(e, err, named, &things, &created) })?;
            // a strong it writes whose target is not held is no error: it is reported at once
            // (spec/sync-set.md §2 Not held), O(the strongs written); past the commit, nothing
            // fails the call (a node closed since reports none)
            for (t, ys) in strongs {
                for target in e.not_held_among(&t, &ys).unwrap_or_default() {
                    e.notify(osis_engine::Note::not_held(t, target));
                }
            }
            Ok(written.map(|w| CommitId(w.id)))
        })
    }

    /// The engine mutation of the recorded ops, against the state `r` holds.
    fn build(self, r: &Reader<'_>) -> Result<Mutation> {
        let acting = self.db.acting;
        let Write { ops, keys, acts_as, .. } = self;
        let mut m = Mutation::new();
        if let Some(a) = acts_as {
            m.author(a);
        }
        let now = r.v.time();
        let key = |i: u32| keys.get(i as usize).ok_or_else(|| Error::Invalid("op names no key of its write".into()));
        for op in ops {
            match op {
                WriteOp::Create(rec) if acting == Some(rec.admin) => {
                    // the client's actor goes away with the client (notes/client-port.md §3)
                    return Err(Error::Invalid("a thin client's actor goes with it, so it creates nothing with it as admin: name one that stays".into()));
                }
                WriteOp::Create(rec) => {
                    m.create(rec);
                }
                // (a commit by itself: `commit`)
                WriteOp::Revert(_) => {}
                // (a client's write says itself what each key is)
                WriteOp::Path { tid, key: k, op } => {
                    let k = key(k)?;
                    // as `at` refuses it: a write through the client port names its keys itself
                    if let Some(why) = not_writable(k.name().as_str()) {
                        return Err(Error::Invalid(why));
                    }
                    if k.signal() {
                        return Err(Error::Invalid(format!("{} is a signal: it is fired, not written (fire)", k.name())));
                    }
                    m.op(tid, k, op)?;
                }
                WriteOp::Fire { tid, key: k, v, replaces } => {
                    let k = key(k)?;
                    if !k.signal() {
                        return Err(Error::Invalid(format!("{} is a value aspect: it is written, not fired (set)", k.name())));
                    }
                    m.op(tid, k, PathOp { path: Vec::new(), op: Op::Set(v) })?;
                    // a replacement is written only where it is honored: never one standing as a
                    // fire of its own elsewhere (spec/history.md §7 Signals)
                    if let Some(o) = replaces {
                        if k.name().ephemeral() {
                            return Err(Error::Invalid(format!("{} is ephemeral: nobody holds its fires, so none is replaced", k.name())));
                        }
                        // only its author replaces a fire, so the write is by that one; and a client only what it fired
                        let by = r.v.header(&o).map(|h| h.author());
                        let own = by.filter(|a| r.v.acts_as(a) && acts_as.is_none_or(|x| x == *a) && acting.is_none_or(|c| crate::read::made_by(&r.v, &o, *a, c)));
                        let own = match own {
                            Some(a) if r.v.replaceable(&tid, &k.name(), &o, &a)? => a,
                            _ => return Err(Error::Invalid(format!("{} on {tid} is not a fire of whoever this write is by listed here, valid, that replaces none itself", CommitId(o)))),
                        };
                        m.author(own);
                        m.replaces(tid, k, o)?;
                    }
                }
                WriteOp::PurgeBy { tid, key: k, by } => {
                    m.purge_by(tid, key(k)?, by)?;
                }
                WriteOp::Ends { tid, key: k, at } => {
                    at.map_or(Ok(()), |t| future(now, t))?;
                    m.expires(tid, key(k)?, at)?;
                }
                WriteOp::PurgeOnReplace { tid, key: k, on } => {
                    m.purge_on_replace(tid, key(k)?, on)?;
                }
                WriteOp::Purge { tid, key: k } => {
                    let k = key(k)?;
                    // an ephemeral aspect's removal would be an ephemeral write: the request
                    // alone makes its writes gone
                    if !(k.signal() || k.ephemeral()) {
                        m.op(tid, k, PathOp { path: Vec::new(), op: Op::RemoveAspect })?;
                    }
                    m.purge(PurgeItem::Aspect { tid, ak: k.name() });
                }
                WriteOp::PurgeCommit { tid, key: k, commit } => {
                    let ak = key(k)?.name();
                    // a fire's replacements held here go with it: a purge of a message purges
                    // every version of it
                    for v in r.v.claims_on(&tid, &ak, &commit) {
                        m.purge_commit(v, tid, ak.clone());
                    }
                    m.purge_commit(commit, tid, ak);
                }
            }
        }
        Ok(m)
    }
}

/// What a `Write` writes at one aspect, or at a position inside one (`path`). What is said of this write alone (`purge_by`,
/// `ends`, `purge_on_replace`) goes before the act.
#[must_use = "say what to write: set, edit, fire, .."]
pub struct WriteAt<'w, 'd, K> {
    w: &'w mut Write<'d>,
    tid: Tid,
    /// The key's index in the write's key table, or why no op on it may be recorded.
    ix: Result<u32>,
    path: Path,
    _k: std::marker::PhantomData<fn() -> K>,
}

impl<'w, 'd, K: Key> WriteAt<'w, 'd, K> {
    /// The key and its index.
    fn key(&self) -> Result<(u32, &Aspect<Value>)> {
        let ix = self.ix.clone()?;
        let k = self.w.keys.get(ix as usize).ok_or_else(|| Error::Invalid("op names no key of its write".into()))?;
        Ok((ix, k))
    }

    /// Records a modifier of this write: `op` of its key's index. One that cannot be recorded fails `commit`.
    fn with(self, op: impl FnOnce(Tid, u32) -> WriteOp) -> Self {
        match self.ix.clone() {
            Ok(key) => self.w.ops.push(op(self.tid, key)),
            Err(e) => drop(self.w.refused.get_or_insert(e)),
        }
        self
    }

    /// The schema type here and one step further in (`None`: untyped).
    fn ty(&self, extra: Option<Step>) -> Result<Option<Type>> {
        let mut p = self.path.clone();
        p.0.extend(extra);
        let k = self.key()?.1;
        let (Some(s), Some(ty)) = (k.schema(), k.ty()) else { return Ok(None) };
        Ok(Some(type_at(s, ty, &p)?.0))
    }

    /// `v` encoded, validated against the writer's schema here (plus one step).
    fn checked<U: Codec>(&self, extra: Option<Step>, v: &U) -> Result<Value> {
        let v = v.to_value();
        if let (Some(t), Some(s)) = (self.ty(extra)?, self.key()?.1.schema()) {
            // the error's path from the aspect's root, not from this position
            validate_write(s, &v, &t).map_err(|e| PathError::new(Path(self.path.0.iter().chain(&e.path.0).cloned().collect()), e.kind))?;
        }
        Ok(v)
    }

    /// Who besides admins may purge this write, instead of as the key's schema says (nobody, where
    /// it says nothing); checked at commit (`Invalid`).
    pub fn purge_by(self, by: PurgeBy) -> Self {
        self.with(|tid, key| WriteOp::PurgeBy { tid, key, by })
    }

    /// When this write ends (`None`: never), instead of as the thing's setting
    /// (`RetentionEntry::expires`) or the key says: at every node the aspect then reads as if it
    /// had never been made. It cannot be changed later. A time not in the future is `Invalid` at
    /// `commit`. Other aspects the same `Write` writes keep their own. What is written into a
    /// value that ends sooner (a reaction to a disappearing message) means nothing once that
    /// value is gone, whatever this says.
    pub fn ends(self, at: Option<Time>) -> Self {
        self.with(|tid, key| WriteOp::Ends { tid, key, at })
    }

    /// Whether this write is purged for everyone once replaced, instead of as the thing's setting
    /// says (`RetentionEntry::purge_on_replace`); it cannot be changed later. A fire is never
    /// replaced, so this says nothing of one.
    pub fn purge_on_replace(self, on: bool) -> Self {
        self.with(|tid, key| WriteOp::PurgeOnReplace { tid, key, on })
    }

    /// Drops writes on the aspect for everyone (`Purge`). A request for one commit
    /// is itself a write on the thing, so it fails `Permission` without write on the thing.
    /// `Purge::All` of a value aspect removes it too. A purge is a durable write, also on an
    /// ephemeral aspect: beside an ephemeral write it fails `commit` with `Invalid`.
    pub fn purge(self, what: Purge) -> Result<()> {
        let (key, _) = self.key()?;
        let tid = self.tid;
        if !self.path.0.is_empty() {
            return Err(Error::Invalid("a purge is of a whole aspect".into()));
        }
        self.w.ops.push(match what {
            Purge::All => WriteOp::Purge { tid, key },
            Purge::Commit(CommitId(commit)) => WriteOp::PurgeCommit { tid, key, commit },
        });
        Ok(())
    }
}

impl<T: Codec> WriteAt<'_, '_, Signal<T>> {
    fn fires(self, v: &T, replaces: Option<osis_base::CommitId>) -> Result<()> {
        let v = self.checked(None, v)?;
        let (key, _) = self.key()?;
        self.w.ops.push(WriteOp::Fire { tid: self.tid, key, v, replaces });
        Ok(())
    }

    /// Fires the signal with `v`: one commit that `on_fire` hears and, unless the key is
    /// ephemeral, `Reads::history` shows. A signal has no current value, so each fire counts, an equal
    /// value too. A `Write` fires a signal once on a thing (a `replace` counts); `Invalid` at
    /// `commit` on a second fire.
    pub fn fire(self, v: &T) -> Result<()> {
        self.fires(v, None)
    }

    /// Replaces fire `original` of an actor this node writes as with `v`, whole: everyone is shown `v` in its place, under its
    /// ID (`Part::edited`), and `on_fire` hears it as a change of `original`. What it said before stays in the history of that
    /// commit (`Scope::Commit`) for as long as the thing keeps it. To drop the earlier text, purge `original` in the same write
    /// (`Purge::Commit` takes every version but this one). It is a fire of the write, as `fire`,
    /// and ends with `original` unless it says otherwise. `Invalid` at `commit` unless `original`
    /// is that actor's fire of this durable signal, in history here, and replaces none
    /// itself (`replace` the fire, never a replacement), or when the thing's setting refuses
    /// replacements (`RetentionEntry::refuse_replace`).
    pub fn replace(self, original: CommitId, v: &T) -> Result<()> {
        self.fires(v, Some(original.0))
    }
}

impl<'w, 'd, T: Codec> WriteAt<'w, 'd, Aspect<T>> {
    /// A position inside the value, whose values read as `U`. Index paths resolve at commit time.
    pub fn path<U: Codec>(mut self, p: Path) -> WriteAt<'w, 'd, Aspect<U>> {
        self.path.0.extend(p.0);
        WriteAt { w: self.w, tid: self.tid, ix: self.ix, path: self.path, _k: std::marker::PhantomData }
    }

    fn op(self, op: Op) -> Result<()> {
        let (key, _) = self.key()?;
        let path = segs(&self.path)?;
        self.w.ops.push(WriteOp::Path { tid: self.tid, key, op: PathOp { path, op } });
        Ok(())
    }

    /// Makes this read `v` until this write ends (`ends`; for ever, where nothing ends it), by writing what differs, and
    /// again what reads so by a write that ends sooner. So a value that is so already writes nothing and tells no one, one that says "online" lasts for as
    /// long as it is set again, and a concurrent change inside the value survives, though a field the app did not touch is
    /// written back if it differs. For "must be exactly this"; what users edit takes `edit`. A map entry that does not exist
    /// yet is made.
    pub fn set(self, v: &T) -> Result<()> {
        let v = self.checked(None, v)?;
        self.op(Op::Set(v))
    }

    /// Writes only what differs between `base` (what the app showed) and `new` (what the user
    /// produced), against the value as it is now: a change made meanwhile to
    /// anything the user did not touch is kept. Of a counter, what `new` is above `base` is added, so edits made apart all
    /// count; of a maximum or minimum, `new` counts beside what others wrote.
    pub fn edit(self, base: &T, new: &T) -> Result<()> {
        let n = self.checked(None, new)?;
        let b = base.to_value();
        let at = segs(&self.path)?;
        let (key, k) = self.key()?;
        let ops = match (k.schema(), self.ty(None)?) {
            (Some(s), Some(t)) => diff_values(Some(&b), &n, &osis_schema::SchemaView::new(s, t)),
            _ => diff_values(Some(&b), &n, &AnyView),
        }
        .map_err(|e| Error::Invalid(e.to_string()))?;
        for mut op in ops {
            op.path.splice(0..0, at.iter().cloned());
            self.w.ops.push(WriteOp::Path { tid: self.tid, key, op });
        }
        Ok(())
    }

    /// Removes the aspect, or at a path a map entry, a set element or a
    /// list element. A range of a list or text: `splice`.
    pub fn remove(mut self) -> Result<()> {
        let op = match self.path.0.pop() {
            None => Op::RemoveAspect,
            Some(Step::Key(k)) => Op::Remove(k),
            Some(Step::Elem(e)) => Op::Remove(e),
            Some(Step::Index(i)) => Op::Delete { at: i, len: 1 },
            _ => return Err(Error::Invalid("only a map entry, set element or list element can be removed (remove() the aspect, or set the field)".into())),
        };
        self.op(op)
    }

    /// Adds `element` to a set, which need not be read for it. One there already is left, unless it would end before this write.
    #[allow(clippy::should_implement_trait)]
    pub fn add<U: Codec>(self, element: &U) -> Result<()> {
        let v = self.checked(Some(Step::Elem(element.to_value())), element)?;
        self.op(Op::Add(v))
    }

    /// Puts `with` in place of the range `at` of a list or text, which need not be read for it. An empty range inserts, and an
    /// empty `with` deletes.
    pub fn splice(self, at: Range<usize>, with: &T) -> Result<()> {
        if at.start > at.end {
            return Err(Error::Invalid(format!("bad range {at:?}")));
        }
        let items = match self.checked(None, with)? {
            Value::Str(s) if s.is_empty() => Vec::new(),
            v @ Value::Str(_) => vec![v],
            Value::List(l) => l,
            _ => return Err(Error::Invalid("only a list or text is spliced".into())),
        };
        let (key, _) = self.key()?;
        let path = segs(&self.path)?;
        let ops = [(!at.is_empty()).then_some(Op::Delete { at: at.start, len: at.len() }), (!items.is_empty()).then_some(Op::Insert { at: at.start, items })];
        self.w.ops.extend(ops.into_iter().flatten().map(|op| WriteOp::Path { tid: self.tid, key, op: PathOp { path: path.clone(), op } }));
        Ok(())
    }

    /// List or text: moves the range so it starts at index `to` of the sequence without it.
    pub fn move_range(self, from: Range<usize>, to: usize) -> Result<()> {
        if from.start > from.end {
            return Err(Error::Invalid(format!("backward range {from:?}")));
        }
        self.op(Op::Move { at: from.start, len: from.len(), to })
    }
}
