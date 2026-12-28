//! Writing (spec/crdt.md §2.3, §4.5, §9; spec/commits.md §1–§3, spec/history.md §2, spec/history.md §9): a `Mutation` collects
//! ops across things; `Engine::commit` resolves them against local state (one delta per
//! aspect, the net effect), takes counters, fills purge-by and expiry from the schema, pages
//! large deltas, checks this node's role on every touched thing, signs, and applies the commit
//! locally in the same store transaction that reserves its counters, so nothing signed leaves
//! the node before its counters are durable.

use super::blobs::{ListBlobs, TxBlobs};
use super::{Core, Engine, State, Tx};
use crate::error::{Error, Result};
use osis_commit::{AspectWrite, CommitBuilder, Form, Kind, PurgeItem, writer_ctx};
use osis_base::{Ak, BlobId, CommitId, CreationRecord, Tid, Role, Ts, Value, Time};
use osis_crdt::{AnyView, DeltaBuilder, CounterRange, Delta, Fragment, Op, PathOp, Source, View, Writer, encode_delta};
use osis_blob::{BlobWriter, Framing};
use osis_schema::core_types::{self as ct, CREATED, is_role_aspect};
use osis_schema::{RawKey, PurgeBy, Schema};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// Ops on one aspect.
#[derive(Clone, Debug, Default)]
pub(crate) struct AspectMut {
    pub ops: Vec<PathOp>,
    pub schema: Option<Arc<Schema>>,
    pub purge_by: Option<PurgeBy>,
    /// Instead of the setting's default (`settle`).
    pub purge_on_replace: Option<bool>,
    /// Instead of the setting's or the schema's default (`Some(None)`: never).
    pub expires: Option<Option<u64>>,
    /// The fire this write replaces (spec/history.md §7 Signals).
    pub replaces: Option<CommitId>,
    /// That fire's floor as this node reads it (`osis_commit::AspectEntry::original_floor`).
    pub original_floor: u64,
}

/// Creation records of a commit by tid (each `tid` is a hash: computed once).
pub(crate) type Creates = BTreeMap<Tid, CreationRecord>;

/// Writes that become one commit.
#[derive(Clone, Debug)]
pub struct Mutation {
    pub(crate) creates: Creates,
    pub(crate) aspects: BTreeMap<(Tid, Ak), AspectMut>,
    /// The client it is held to (`Mutation::confine`).
    pub(crate) confined: Option<Tid>,
    /// Commit-form dots (spec/commits.md §3); else session form.
    pub(crate) commit_form: bool,
    pub(crate) purge: Vec<PurgeItem>,
    /// Purge items by commit ID, named by their stamp at commit (`Core::purge_item`).
    pub(crate) purge_named: Vec<(CommitId, Tid, Ak)>,
    pub(crate) undoes: Option<CommitId>,
    pub(crate) list: Option<osis_perm::CommitList>,
    /// Role flows judge their own authority (may-grant grants, self-revokes).
    pub(crate) unchecked: bool,
    /// The actor it is written as, where its caller names one.
    pub(crate) author: Option<Tid>,
    /// What signs it, where its flow says: at a level, or with more keys than the author's own (`Mutation::signed`, `level`).
    pub(crate) by: Option<osis_crypto::Signer>,
    pub(crate) level: Option<Role>,
    /// The commits a vouch's words are against (spec/actors.md §5).
    pub(crate) against: Vec<CommitId>,
    /// Map entries to reset whatever their liveness here (spec/crdt.md §5.6): an explicit revoke
    /// of a grant already revoked (role flows).
    pub(crate) dead_resets: BTreeMap<(Tid, Ak), Vec<(osis_crdt::Dot, Value)>>,
    /// Map keys holding no entry to reset anyway (spec/permissions.md §2.1: a revoke of a mint
    /// admin's record grant, stored nowhere): each gets an entry of the delta's own, at a fresh
    /// counter, holding nothing but the reset, so the revoke names its key and its creation is
    /// the delta itself.
    pub(crate) fresh_resets: BTreeMap<(Tid, Ak), Vec<Value>>,
    /// Aspects whose hidden records this commit resets (`Fragment::sweep`, compaction).
    pub(crate) sweeps: BTreeSet<(Tid, Ak)>,
    /// Chunk and node blobs never reused, written afresh (`Engine::relink`).
    pub(crate) fresh: std::collections::BTreeSet<osis_base::BlobId>,
    /// The commit's `ts`, when taken before the commit (an ephemeral mutation's, a revert's).
    pub(crate) ts: Option<Ts>,
    /// The keys of its thing a role commit's new key supersedes (spec/keys.md §1).
    pub(crate) supersedes: Vec<osis_base::KeyId>,
    /// What a role commit names of its thing's others, where its flow read it (as `path`); none: what
    /// is held as it is made (`State::role_head`).
    pub(crate) head: Option<osis_commit::RoleHead>,
    /// The actors whose revoke in a role commit says retain (spec/keys.md §13 Retain).
    pub(crate) retains: Vec<Tid>,
}

impl Default for Mutation {
    fn default() -> Mutation {
        Mutation::new()
    }
}

fn ak_of<K: RawKey>(key: &K) -> Result<Ak> {
    Ak::new(key.ak()).map_err(|_| Error::Misuse("invalid AK"))
}

impl Mutation {
    pub fn new() -> Mutation {
        Mutation { creates: Creates::new(), aspects: BTreeMap::new(), confined: None, commit_form: false, purge: Vec::new(), purge_named: Vec::new(), undoes: None, list: None, unchecked: false, author: None, by: None, level: None, against: Vec::new(), dead_resets: BTreeMap::new(), fresh_resets: BTreeMap::new(), sweeps: BTreeSet::new(), fresh: Default::default(), ts: None, supersedes: Vec::new(), head: None, retains: Vec::new() }
    }

    /// Holds the mutation to what a client of this node, the actor `client`, may do itself (`Engine::write`, engine/acting.rs).
    pub fn confine(&mut self, client: Tid) -> &mut Self {
        self.confined = Some(client);
        self
    }

    /// Writes as `actor`; else as the one of this node's with the best role on all it writes (`State::writer`).
    pub fn author(&mut self, actor: Tid) -> &mut Self {
        self.author = Some(actor);
        self
    }

    /// Signed `by`, at `level` (a succession).
    pub(crate) fn signed(&mut self, by: osis_crypto::Signer, level: Role) -> &mut Self {
        (self.by, self.level) = (Some(by), Some(level));
        self
    }

    /// Commit-form dots (spec/commits.md §3).
    pub fn commit_form(&mut self) -> &mut Self {
        self.commit_form = true;
        self
    }

    /// Records a new thing; its `created.0` goes into this commit.
    pub fn create(&mut self, record: CreationRecord) -> Tid {
        let t = record.tid();
        self.creates.insert(t, record);
        t
    }

    fn entry<K: RawKey>(&mut self, tid: Tid, key: &K) -> Result<&mut AspectMut> {
        let ak = ak_of(key)?;
        let e = self.aspects.entry((tid, ak)).or_default();
        if e.schema.is_none() {
            e.schema = key.shared_schema();
        }
        Ok(e)
    }

    /// An op at a path (validated by the crdt against the writer's view).
    pub fn op<K: RawKey>(&mut self, tid: Tid, key: &K, op: PathOp) -> Result<&mut Self> {
        self.entry(tid, key)?.ops.push(op);
        Ok(self)
    }

    /// Makes the aspect read `v` (structural diff, spec/crdt.md §9).
    pub fn set<K: RawKey>(&mut self, tid: Tid, key: &K, v: &K::T) -> Result<&mut Self> {
        let v = key.encode(v);
        key.validate(&v)?;
        self.op(tid, key, PathOp { path: Vec::new(), op: Op::Set(v) })
    }

    /// Resets the aspect, then writes `v`.
    pub fn replace<K: RawKey>(&mut self, tid: Tid, key: &K, v: &K::T) -> Result<&mut Self> {
        let v = key.encode(v);
        key.validate(&v)?;
        self.op(tid, key, PathOp { path: Vec::new(), op: Op::Replace(v) })
    }

    /// Removes the aspect (spec/crdt.md §4.3: absent afterwards).
    pub fn remove_aspect<K: RawKey>(&mut self, tid: Tid, key: &K) -> Result<&mut Self> {
        self.op(tid, key, PathOp { path: Vec::new(), op: Op::RemoveAspect })
    }

    /// Resets the hidden records of `(tid, ak)` (`Fragment::sweep`); the schema gives its purge-by.
    pub(crate) fn sweep(&mut self, tid: Tid, ak: Ak, schema: Option<Arc<Schema>>) {
        self.aspects.entry((tid, ak.clone())).or_default().schema = schema;
        self.sweeps.insert((tid, ak));
    }

    /// Purge-by for this aspect's delta, instead of the schema default (spec/history.md §2).
    pub fn purge_by<K: RawKey>(&mut self, tid: Tid, key: &K, r: PurgeBy) -> Result<&mut Self> {
        self.entry(tid, key)?.purge_by = Some(r);
        Ok(self)
    }

    /// Whether this aspect's delta is purged on replace, instead of as the setting held says
    /// (spec/history.md §3).
    pub fn purge_on_replace<K: RawKey>(&mut self, tid: Tid, key: &K, on: bool) -> Result<&mut Self> {
        self.entry(tid, key)?.purge_on_replace = Some(on);
        Ok(self)
    }

    /// Expiry T (wall ms; `None`: never) for this aspect's delta, instead of the setting's or the
    /// schema's default, raised to just after the commit's `ts` if that
    /// has passed it (spec/history.md §9).
    pub fn expires<K: RawKey>(&mut self, tid: Tid, key: &K, t: impl Into<Option<Time>>) -> Result<&mut Self> {
        self.entry(tid, key)?.expires = Some(t.into().map(|t| t.0));
        Ok(self)
    }

    /// The write of `key` on `tid` replaces fire `original` (spec/history.md §7 Signals), taking
    /// its expiry where it says none of its own.
    pub fn replaces<K: RawKey>(&mut self, tid: Tid, key: &K, original: CommitId) -> Result<&mut Self> {
        self.entry(tid, key)?.replaces = Some(original);
        Ok(self)
    }

    /// Expiry T (wall ms) for the delta of every aspect written so far (`expires`).
    pub fn expires_all(&mut self, t: Time) -> &mut Self {
        for a in self.aspects.values_mut() {
            a.expires = Some(Some(t.0));
        }
        self
    }

    /// Makes this the destruction of `tid` (spec/history.md §11): a role commit of its own.
    pub fn destroy(&mut self, tid: Tid) -> Result<&mut Self> {
        Ok(self.purge(PurgeItem::Aspect { tid, ak: ak_of(&CREATED)? }))
    }

    /// A purge request item (spec/history.md §8); the commit writes `purge.0` on its thing (`commit_in`).
    pub fn purge(&mut self, item: PurgeItem) -> &mut Self {
        self.purge.push(item);
        self
    }

    /// A purge request item naming commit `c`'s delta on `(tid, ak)` by its stamp
    /// (`PurgeItem::Commit`): `UnknownCommit` at commit unless its header is held here.
    pub fn purge_commit(&mut self, c: CommitId, tid: Tid, ak: Ak) -> &mut Self {
        self.purge_named.push((c, tid, ak));
        self
    }

    /// Makes this an undo of `target` (spec/history.md §14) acting for the thing the mutation acts for; the
    /// mutation may carry no other ops (`Misuse` at commit).
    pub fn undo(&mut self, target: CommitId) -> &mut Self {
        self.undoes = Some(target);
        self
    }

    /// Stamps it `ts`, not now: a leave by which a party gives way (`Engine::give_way`), or what a hostile one dates back.
    pub fn dated(&mut self, ts: Ts) -> &mut Self {
        self.ts = Some(ts);
        self
    }
    /// The list of an explicit lowering or a vouch (role flows).
    pub fn list(&mut self, f: osis_perm::CommitList) -> &mut Self {
        self.list = Some(f);
        self
    }

    /// Skips the plain role check (role flows judge may-grant grants and self-revokes).
    pub(crate) fn unchecked(&mut self) -> &mut Self {
        self.unchecked = true;
        self
    }

    pub fn is_empty(&self) -> bool {
        self.creates.is_empty() && self.aspects.is_empty() && self.purge.is_empty() && self.purge_named.is_empty() && self.undoes.is_none()
    }
}

/// The role a write of `ak` needs (spec/permissions.md §1.1, spec/commits.md §2, spec/validity.md §2): admin for grants,
/// `actor.0` and admin-only (`^`) aspects; write for keys and other content.
pub(crate) fn required_role(ak: &str) -> Role {
    match ak {
        "roles.0" | "actor.0" => Role::Admin,
        _ if Ak::markers_of(ak).admin_only => Role::Admin,
        _ => Role::Write,
    }
}

pub fn role_of(core: &crate::engine::State, node: &Tid, tid: &Tid, ts: Ts) -> Option<Role> {
    core.perm().on(tid).role(node, tid, Some(&osis_perm::Key { ts, author: *node, commit: CommitId([0; 32]), part: 0 }), osis_perm::Side::Own)
}

/// What a fire its thing's setting keeps no history for fails with (spec/history.md §7 Signals:
/// a fire is history, so one in none cannot be written).
pub(crate) const FIRE_IN_NO_HISTORY: &str = "a fire is history: the thing's setting keeps no history for this signal";

/// Looks up the creation record of a thing not yet held: the commit's own.
pub(crate) type Records<'a> = &'a dyn Fn(&Tid) -> Option<&'a CreationRecord>;

/// The role `actor` has on `tid` now: one not yet held (`records`) has its record grant alone.
pub(crate) fn role_with(core: &State, actor: Tid, records: Records<'_>, tid: &Tid) -> Option<Role> {
    match records(tid) {
        Some(r) => (r.mint_admin().unwrap_or(*tid) == actor).then_some(Role::Admin),
        None => core.role_now(&actor, tid),
    }
}

/// May `actor` write `ak` of `tid` now?
pub(crate) fn check_authority(core: &Core, actor: Tid, records: Records<'_>, tid: &Tid, ak: &str) -> Result<()> {
    check_role(core, actor, records, tid, required_role(ak))
}

/// `check_authority` needing role `need`.
pub(crate) fn check_role(core: &Core, actor: Tid, records: Records<'_>, tid: &Tid, need: Role) -> Result<()> {
    // a thing pending: this node writes nothing there (spec/validity.md §5.4)
    if core.fork_pending(tid) {
        return Err(Error::Pending(*tid));
    }
    if role_with(core, actor, records, tid) >= Some(need) {
        return Ok(());
    }
    Err(Error::Permission { tid: *tid, needs: need })
}

/// Whether this node may write on a held thing now (`may_write_held`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MayWrite {
    Yes,
    /// Not yet: the setting this node knows the thing has is not here; it may arrive. Or the thing is pending on a fork here (spec/validity.md §5.4), until a side is chosen.
    Later,
    /// Not on what is held: the thing does not exist here (or was destroyed), or the node lacks the role.
    No,
}

/// Whether the thing exists here (`State::exists`), this node holds the setting they
/// are written under (`State::awaits_setting`), and the thing is not pending on a fork here
/// (`State::fork_pending`: an upkeep write there would fail `Pending`).
pub(crate) fn may_write_on(tx: &mut Tx<'_>, tid: &Tid) -> Result<MayWrite> {
    Ok(may_write_held(&tx.core.st, tid))
}

/// `may_write_on`, over the stamped state alone (a verdict's read, `retention::replace`).
pub(crate) fn may_write_held(st: &super::State, tid: &Tid) -> MayWrite {
    if !st.exists(tid) {
        return MayWrite::No;
    }
    if !st.awaits_setting(tid) && !st.fork_pending(tid) { MayWrite::Yes } else { MayWrite::Later }
}


/// The key a commit writes `t` under (spec/keys.md §10): this node's write key; for a thing `creates`
/// mints, derived from that of the first thing up its chain it does not.
pub(crate) fn write_under(core: &State, creates: &Creates, t: &Tid) -> Option<(osis_base::KeyId, osis_crypto::ReadKey)> {
    let Some(rec) = creates.get(t) else { return core.write_key(t) };
    let m = rec.mint_admin()?;
    let first = creates.get(&m).and_then(CreationRecord::keys).map(|k| BTreeSet::from([k.at(Role::Read).id()]));
    let current = first.or_else(|| Some(core.actor_view(&m)?.current(Role::Read).clone()))?;
    let base = core.secrets_of(&m).into_iter().find(|s| current.contains(&s.id()))?;
    let d = base.derive(t);
    Some((osis_keys::derived_id(t, &base.id(), &d.check(t)), d))
}

/// Readies each of `things`, written by a content commit minting `creates`, to be encrypted
/// (spec/keys.md §5, §10): the rotation due of the thing its key comes from goes
/// first, but in a memory transaction, which writes no role commit (`Engine::write` readies an
/// ephemeral write before it). `NotHeld` for a thing whose key has not come, `Permission` where
/// another must rotate first.
pub(crate) fn ready_to_write(tx: &mut Tx<'_>, creates: &Creates, things: &BTreeSet<Tid>) -> Result<()> {
    if tx.core.faults.skip_writer_rules {
        return Ok(());
    }
    for t in things {
        if !creates.contains_key(t) && !tx.core.exists(t) {
            return Err(Error::UnknownThing(*t));
        }
        if tx.core.fork_pending(t) {
            return Err(Error::Pending(*t));
        }
        // the first thing up its chain this commit does not mint: whose key it is written under
        let Some(rec) = creates.get(t).or_else(|| tx.core.created(t)) else { continue };
        let top = if creates.contains_key(t) { rec.mint_admin().filter(|m| !creates.contains_key(m)) } else { Some(*t) };
        let Some(top) = top else { continue };
        if !tx.core.may_encrypt(&top) && !tx.txn.is_memory() {
            crate::keys::act::ready(tx, top, &mut crate::flows::Done::default())?;
        }
        if !tx.core.may_encrypt(&top) {
            let reads = tx.core.role_here(&top) >= Some(Role::Read);
            return Err(if reads && tx.core.write_key(&top).is_none() { Error::NotHeld(*t) } else { Error::Permission { tid: *t, needs: Role::Write } });
        }
    }
    Ok(())
}

/// A thing is minted only with an actor as mint admin (spec/permissions.md §1.3 Mint admin): the
/// writer's check, `NotActor` naming any other.
pub(crate) fn check_mint_admin(core: &Core, rec: &CreationRecord) -> Result<()> {
    match rec.mint_admin() {
        Some(m) if !core.is_actor(&m) && !core.faults.skip_writer_rules => Err(Error::NotActor(m)),
        _ => Ok(()),
    }
}

/// `created.0` of `rec`: one write of its record by a writer at `ts` under `src` from counter
/// `lo`, and the next unused counter.
pub(crate) fn mint_created(rec: &CreationRecord, ts: Ts, src: Source, lo: u64) -> Option<(Fragment, u64)> {
    let w = Writer::new(ts, src, lo);
    let view = osis_schema::core_schema().view(CREATED.ak())?;
    let (f, r) = run_ops(&Fragment::default(), w, &[PathOp { path: Vec::new(), op: Op::Set(rec.to_value()) }], &view).ok()??;
    Some((f, r.hi))
}

/// Whether `f` is exactly what `mint_created` makes of `rec` under some source (spec/commits.md
/// §2): no other write (losing junk every node would keep) fits.
pub(crate) fn writes_record(f: &Fragment, rec: &CreationRecord) -> bool {
    let writes = f.writes();
    let Some((first, Some(ts))) = writes.first() else { return false };
    if writes.iter().any(|(d, t)| d.src != first.src || *t != Some(*ts)) {
        return false;
    }
    let lo = writes.iter().map(|(d, _)| d.ctr).min().unwrap_or(first.ctr);
    mint_created(rec, *ts, first.src.clone(), lo).is_some_and(|(m, _)| m == *f)
}

pub(crate) fn run_ops<V: View>(state: &Fragment, w: Writer, ops: &[PathOp], view: &V) -> Result<Option<(Fragment, CounterRange)>> {
    let mut b = DeltaBuilder::new(state, w);
    for op in ops {
        b.apply(op, view)?;
    }
    Ok(b.finish())
}

/// One aspect's delta before encoding.
pub(crate) struct Resolved {
    pub tid: Tid,
    pub ak: Ak,
    pub fragment: Fragment,
    pub lo: u64,
    pub hi: u64,
    pub settled: Settled,
    /// The fire this delta replaces (spec/history.md §7 Signals).
    pub replaces: Option<CommitId>,
    /// That fire's floor (`osis_commit::AspectEntry::original_floor`).
    pub original_floor: u64,
    /// A snapshot delta's state (`fragment` unused), frontiers, absorbed commits and facts
    /// (spec/crdt.md §8).
    pub snapshot: Option<SnapshotPart>,
    /// Chunk blobs of large values the delta introduces.
    pub chunks: Vec<BlobId>,
}

/// A snapshot delta (spec/crdt.md §8): its state, read a page at a time as it is encoded.
pub(crate) struct SnapshotPart {
    pub state: crate::retention::snapshot::SnapState,
    pub frontiers: osis_crdt::Frontiers,
    pub absorbed: std::collections::BTreeMap<osis_base::CommitId, Tid>,
    pub facts: osis_crdt::Facts,
}

/// Inputs of a commit other than its deltas.
#[derive(Clone)]
pub(crate) struct CommitPlan {
    pub kind: Kind,
    pub ts: Ts,
    pub form: Form,
    pub creates: Creates,
    pub purge: Vec<PurgeItem>,
    pub undoes: Option<CommitId>,
    pub list: Option<osis_perm::CommitList>,
    /// What signs it: the author, at the least level that will do (spec/actors.md §4.1).
    pub by: osis_crypto::Signer,
    /// The level it is signed at, for who made it (`State::way_in`).
    pub level: Role,
    /// What a role commit names of its thing's others (spec/commits.md §2 Basis).
    pub role: Option<osis_commit::RoleHead>,
    /// The own-cover marker (`retention::snapshot::write_snapshot`).
    pub own_cover: bool,
}

/// What a delta's header entry says of its retention (spec/history.md §2, §3, §9): as asked, or
/// settled (`settle`).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Asked {
    pub purge_by: Option<PurgeBy>,
    pub purge_on_replace: Option<bool>,
    pub expires: Option<Option<u64>>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Settled {
    pub purge_by: PurgeBy,
    pub purge_on_replace: bool,
    pub expires: Option<u64>,
}

/// The settings a commit writes itself, by thing.
pub(crate) type OwnSettings = BTreeMap<Tid, osis_schema::core_types::RetentionSetting>;

/// The entry a write of `ak` on `tid` takes its defaults from (spec/history.md §3 Defaults of a
/// write): the one of the setting its commit writes there (`own`), else of the newest valid one held.
fn governing(core: &Core, own: &OwnSettings, tid: &Tid, ak: &Ak) -> Option<osis_schema::core_types::RetentionEntry> {
    match own.get(tid) {
        Some(s) => s.entry(ak).cloned(),
        None => crate::apply::validity::setting_now(core, tid)?.entry(ak).cloned(),
    }
}

/// What one aspect's delta in a commit of `kind` at `ts` carries: as `asked`, else as its
/// governing setting says (`governing`), the schema's defaults, the untyped default. Purged on
/// replace is only a value's write outside fixed retention. The record and a setting take no
/// default expiry: the one ends as its record says, the other would end what it sets. A replace of
/// a fire the setting makes `final` is refused.
#[allow(clippy::too_many_arguments)]
pub(crate) fn settle(core: &Core, own: &OwnSettings, memory: bool, kind: Kind, ts: Ts, tid: &Tid, ak: &Ak, schema: Option<&Schema>, replaces: bool, asked: Asked) -> Result<Settled> {
    let ephemeral = memory || ak.ephemeral();
    let defaults = schema.and_then(|s| s.defaults(ak.as_str()));
    let fixed = osis_commit::retention::fixed_purge_by(ak.as_str()).is_some();
    // a hostile test writer writes what it is told
    let entry = (kind == Kind::Content && !core.faults.skip_writer_rules && !fixed).then(|| governing(core, own, tid, ak)).flatten();
    if replaces && entry.as_ref().is_some_and(|q| q.r#final) {
        return Err(Error::Misuse("editing is off here: the thing's setting makes its fires final"));
    }
    let purge_by = if ephemeral {
        // `writer` (spec/commits.md §2)
        osis_commit::retention::EPHEMERAL_PURGE_BY
    } else {
        match kind {
            // a snapshot's own (`Engine::snapshot`), never from schema defaults
            Kind::Snapshot => asked.purge_by.unwrap_or(osis_commit::retention::SNAPSHOT_PURGE_BY),
            // a hostile test writer writes the purge-by it is told
            _ => match asked.purge_by.filter(|_| core.faults.skip_writer_rules) {
                Some(r) => r,
                None => osis_commit::retention::write_purge_by(ak.as_str(), defaults.as_ref(), asked.purge_by)?,
            },
        }
    };
    let expires = match kind {
        Kind::Content if matches!(ak.as_str(), osis_commit::retention::CREATED | osis_commit::retention::RETENTION) => osis_commit::retention::write_expires(ak.as_str(), ts, None, asked.expires)?,
        Kind::Content => {
            let e = match asked.expires {
                None => entry.as_ref().and_then(|q| q.expires_at(ts.wall_ms().0).ok_or(Error::Misuse("expiry out of range")).transpose()).transpose()?.map(Some),
                e => e,
            };
            osis_commit::retention::write_expires(ak.as_str(), ts, defaults.as_ref(), e)?
        }
        // an expiring snapshot's: the expiry of the values it carries (spec/crdt.md §8)
        Kind::Snapshot => asked.expires.flatten(),
        _ => None,
    };
    let value = kind == Kind::Content && !ak.signal() && !fixed;
    let purge_on_replace = value && asked.purge_on_replace.unwrap_or_else(|| entry.is_some_and(|q| q.purge_on_replace));
    Ok(Settled { purge_by, purge_on_replace, expires })
}

/// `t`'s dedup secret, held or minted by the commit.
pub(crate) fn dedup_of(core: &State, creates: &Creates, t: &Tid) -> Option<osis_crypto::Secret32> {
    creates.get(t).map(|r| osis_crypto::dedup_secret(r.nonce())).or_else(|| core.dedup(t))
}

/// Blob framing of one aspect's delta ending at `expires` in a commit creating `creates`
/// (spec/wire.md §5): its thing's dedup secret, of the class of `memory` (a memory commit's blobs are held in
/// memory).
pub(crate) fn framing_for(core: &Core, memory: bool, creates: &Creates, tid: &Tid, expires: Option<u64>) -> Result<Framing> {
    let dedup = dedup_of(core, creates, tid).ok_or(Error::UnknownThing(*tid))?;
    let class = if memory { osis_blob::Class::Ephemeral } else { osis_blob::Class::Durable };
    Ok(Framing { dedup, expiry: expires.map(Time), class })
}

/// The writes of a compacting writer's sweep of `(tid, ak)` at stamp `r` (`Fragment::sweep`).
pub(crate) fn sweep_of(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak, r: &osis_crdt::Stamp) -> Result<Option<Fragment>> {
    let Some(st) = crate::retention::snapshot::SnapState::stored(tx, tid, ak, crate::retention::snapshot::Carries::AllBut(Vec::new()))? else { return Ok(None) };
    let core = &*tx.core;
    let reflected = |d: &osis_crdt::Dot| crate::apply::copies::reflected(core, tid, ak, d);
    let out = st.walk(&mut tx.txn, tid, ak, |p| osis_crdt::sweep_paged(p, r, &reflected))?;
    // debug builds: the sweep read a page at a time is the whole state's
    #[cfg(debug_assertions)]
    if let Some(idx) = &st.pages {
        osis_base::costs::paused(|| -> Result<()> {
            let mut whole = tx.cached(tid, ak).cloned().unwrap_or_default();
            super::pages::load_all(&mut tx.txn, tid, ak, &mut idx.clone(), &mut whole)?;
            let core = &*tx.core;
            assert_eq!(out, whole.sweep(r, &|d| crate::apply::copies::reflected(core, tid, ak, d)), "a sweep read a page at a time is the whole state's");
            Ok(())
        })?;
    }
    Ok(out)
}

/// The writer's own source: its session, or for commit form a placeholder commit that sorts
/// below every other commit like the real one will (spec/crdt.md §3.3).
fn own_source(form: Form, node: Tid) -> Source {
    form.own_source(node, osis_base::CommitId([0; 32]))
}

/// The session nonce a form's counters are kept under (none for commit form).
pub(crate) fn nonce_of(form: Form) -> [u8; osis_crdt::SESSION_NONCE_LEN] {
    match form {
        Form::Session(n) => n,
        Form::Commit => [0; osis_crdt::SESSION_NONCE_LEN],
    }
}

/// Encodes, pages, reserves counters, builds, signs and applies locally. Returns the ID.
pub(crate) fn build_and_apply(tx: &mut Tx<'_>, plan: CommitPlan, deltas: Vec<Resolved>) -> Result<CommitId> {
    let built = build(tx, plan, deltas)?;
    let id = built.commit.id();
    // roles are checked before anything leaves the node: a request dropping nothing is refused
    match tx.core.faults.skip_writer_rules {
        false => crate::retention::check_request(tx.core, &built.commit.header, &id)?,
        // hostile test authors: the blob as sent, whatever this node's own copy drops of it
        true => drop(tx.core.faults.forged.insert(id, built.commit.encode())),
    }
    let received = tx.now();
    crate::apply::apply_local(tx, &built.commit, built.signed, received)?;
    crate::per_unit::opened::note_own(tx, &built.commit);
    Ok(id)
}


/// Who makes a commit by `author` signed at `level`, for those behind it, one step in at a time (spec/actors.md §6): what each
/// signs with, and the key it is sealed under.
pub(crate) fn made_by(core: &State, author: &Tid, level: Role) -> Result<Vec<(osis_crypto::ReadKey, osis_crypto::Signer)>> {
    let way = core.way_in(author, level).ok_or(Error::Misuse("no way to act as the author"))?;
    let steps = way.iter().map(|(a, g)| Some((core.write_key(a)?.1.clone(), core.signer(g, level)?))).collect::<Option<Vec<_>>>();
    steps.ok_or(Error::Misuse("no key to say who made it under"))
}

/// Encodes, pages, reserves counters, builds and signs.
fn build(tx: &mut Tx<'_>, plan: CommitPlan, deltas: Vec<Resolved>) -> Result<osis_commit::Built> {
    let node = plan.by.by().actor;
    let mut writes = Vec::with_capacity(deltas.len());
    for mut d in deltas {
        let Settled { purge_by, purge_on_replace, expires } = d.settled;
        let framing = framing_for(tx.core, tx.txn.is_memory(), &plan.creates, &d.tid, expires)?;
        let cx = writer_ctx(plan.form, plan.kind, plan.ts, node, d.lo, d.hi);
        #[cfg(debug_assertions)]
        if let Some(s) = &d.snapshot {
            osis_base::costs::paused(|| s.state.check_whole(tx, &d.tid, &d.ak, s, &cx))?;
        }
        let bytes = {
            let mut blobs = TxBlobs::new(&mut tx.blobs, tx.txn.is_memory());
            let mut nonce = [0u8; osis_crdt::NONCE_LEN];
            tx.rng.fill_bytes(&mut nonce);
            let mut bw = BlobWriter::new(&framing, &mut blobs, &mut *tx.rng);
            match d.snapshot.take() {
                Some(s) => s.state.walk(&mut tx.txn, &d.tid, &d.ak, |st| osis_crdt::encode_paged_snapshot(&nonce, st, &s.frontiers, &s.absorbed, &s.facts, &cx, Some(&mut bw)))?,
                None => encode_delta(&Delta { nonce, fragment: std::mem::take(&mut d.fragment) }, &cx, Some(&mut bw))?,
            }
        };
        // trees written for values the resolved delta does not hold (an edit's item paired
        // with one deleted concurrently) are not kept
        if !d.chunks.is_empty() {
            let linked: BTreeSet<BlobId> = super::large::delta_links(tx, &framing.dedup, &bytes)?.iter().map(|l| l.blob).collect();
            for b in d.chunks.iter().filter(|b| !linked.contains(*b)) {
                tx.blobs.release(b, tx.txn.is_memory())?;
            }
        }
        if plan.form.counted() && plan.kind.has_own_writes() {
            let first = tx.txn.reserve_counters(&d.tid, &d.ak, &nonce_of(plan.form), d.hi.saturating_sub(d.lo))?;
            if first != d.lo {
                return Err(Error::Misuse("counter moved under the writer"));
            }
        }
        writes.push(AspectWrite { tid: d.tid, ak: d.ak, lo: d.lo, hi: d.hi, delta: bytes, purge_by, purge_on_replace, expires, replaces: d.replaces, original_floor: d.original_floor });
    }
    let mut b = CommitBuilder::new(plan.kind, plan.ts, plan.form);
    b.aspects = writes;
    b.purge = plan.purge;
    b.undoes = plan.undoes;
    b.list = plan.list.map(|f| f.ids());
    b.role = plan.role;
    b.own_cover = plan.own_cover;
    // a commit built in a memory transaction is a memory commit (spec/commits.md §2, §3)
    b.ephemeral = tx.txn.is_memory().then_some(osis_commit::EphClass::Plain);
    let built = {
        let core: &Core = tx.core;
        let mut seed = [0u8; 32];
        tx.rng.fill_bytes(&mut seed);
        let mut list_rng = osis_crypto::SeededRng::from_seed(seed);
        let mut sink = ListBlobs { blobs: TxBlobs::new(&mut tx.blobs, tx.txn.is_memory()), rng: &mut list_rng };
        let steps = made_by(core, &node, plan.level)?;
        let behind: Vec<osis_commit::Behind> = steps.iter().map(|(key, by)| osis_commit::Behind { key, by }).collect();
        b.build(&plan.by, &behind, &|t| dedup_of(core, &plan.creates, t), &mut sink, &mut *tx.rng)
    };
    let built = match built {
        // an ephemeral commit that still does not fit a blob, chunked and paged, is refused at the
        // writer (spec/sync-compaction.md §2), as `Misuse` (notes/ephemeral.md)
        Err(osis_commit::Error::Build(osis_commit::COMMIT_PAST_BLOB)) if tx.txn.is_memory() => return Err(Error::Misuse("an ephemeral commit does not fit a blob")),
        b => b?,
    };
    Ok(built)
}

impl Engine {
    /// Tests: a new thing whose mint admin is `admin`, created by `m` (spec/data-model.md §1) and
    /// held where it lives (`hold_where_it_lives`).
    #[doc(hidden)]
    pub fn new_thing(&mut self, m: &mut Mutation, admin: Tid) -> Tid {
        self.new_expiring_thing(m, admin, None)
    }

    /// Tests: `new_thing` ending at `expires`, with every write of `m` so far.
    #[doc(hidden)]
    pub fn new_expiring_thing(&mut self, m: &mut Mutation, admin: Tid, expires: Option<Time>) -> Tid {
        let t = m.create(self.thing_record(admin, expires));
        self.hold_where_it_lives(m, t, admin);
        if let Some(at) = expires {
            m.expires_all(at);
        }
        t
    }

    /// Tests: writes in `m` the strong that holds `t`, minted with admin `admin` (spec/sync-set.md §2
    /// Minting a thing): from `admin` where that is a thing `m` makes or the node holds, else from
    /// the node root.
    #[doc(hidden)]
    #[allow(clippy::expect_used)] // tests: an op on a static core aspect
    pub fn hold_where_it_lives(&self, m: &mut Mutation, t: Tid, admin: Tid) {
        let held = m.creates.contains_key(&admin) || self.closure_holds(&admin);
        let by = if held { admin } else { self.core.tid() };
        m.op(by, &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(t)) }).expect("holds.0 takes a strong");
    }

    /// The creation record of a new thing whose mint admin is `admin`, ending at `expires`
    /// (`None`: never; `Mutation::create` writes it, its `created.0` expiring then).
    pub fn thing_record(&mut self, admin: Tid, expires: Option<Time>) -> CreationRecord {
        crate::identity::thing_record(admin, expires.map(|t| t.0), &mut *self.rng)
    }

    /// Commits `m` as one commit, each thing it mints as an actor in a rotation commit of its own
    /// ahead of it (spec/keys.md §5); `None` when it changes nothing. `Clash` when its
    /// deltas cannot share one (spec/history.md §3, spec/history.md §9).
    pub fn commit(&mut self, m: Mutation) -> Result<Option<CommitId>> {
        self.run(|tx| commit_in(tx, m))
    }
}

/// Commits `m` in `tx` as one commit (`commit_mutation`), the things it mints as actors first
/// (`acting::mint_actors_in`) and its writes on the node root after, in a commit of their own
/// where it writes anything else (spec/sync-set.md §1): a commit carrying a shared thing never
/// shows its readers that the node root was written. The commit of `m`'s other writes, else
/// the node root's; none when it changes nothing.
pub(crate) fn commit_in(tx: &mut Tx<'_>, mut m: Mutation) -> Result<Option<CommitId>> {
    // a request goes with a write of `purge.0` on each thing it names (spec/history.md §8 Purge)
    let purged: BTreeSet<Tid> = m.purge.iter().map(|p| *p.tid()).chain(m.purge_named.iter().map(|x| x.1)).collect();
    let now = tx.core.now();
    for t in purged {
        m.op(t, &ct::PURGE, PathOp { path: Vec::new(), op: Op::Replace(osis_schema::Codec::to_value(&now)) })?;
    }
    let own = node_part(&mut m, tx.core.tid());
    // records alone travel as role commits, which write one thing each (spec/commits.md §2)
    let records = m.aspects.is_empty() && m.purge.is_empty() && m.undoes.is_none() && m.creates.values().all(|r| r.expires().is_none());
    let mut id = None;
    while records && m.creates.len() > 1 {
        let Some((_, rec)) = m.creates.pop_first() else { break };
        let mut one = Mutation { author: m.author, ..Mutation::new() };
        one.create(rec);
        id = id.or(commit_mutation(tx, one)?);
    }
    let last = commit_mutation(tx, m)?;
    let id = id.or(last);
    let Some(l) = own else { return Ok(id) };
    let other = commit_mutation(tx, l)?;
    Ok(id.or(other))
}

/// The writes of `m` on node root `n`, taken out into a mutation of their own where `m` writes
/// anything else too (`commit_in`).
fn node_part(m: &mut Mutation, n: Tid) -> Option<Mutation> {
    let others = m.creates.keys().any(|t| *t != n) || !m.purge.is_empty() || m.aspects.keys().any(|k| k.0 != n);
    if !others || !m.aspects.keys().any(|k| k.0 == n) {
        return None;
    }
    let mut l = Mutation::new();
    l.confined = m.confined;
    let picked: Vec<(Tid, Ak)> = m.aspects.keys().filter(|k| k.0 == n).cloned().collect();
    for k in picked {
        if let Some(a) = m.aspects.remove(&k) {
            l.aspects.insert(k, a);
        }
    }
    Some(l)
}

/// What role commit `m` names (spec/commits.md §2): its basis and the list beside it, as its flow read
/// them or as held now, and the keys it supersedes. It writes one thing.
fn role_head(tx: &Tx<'_>, m: &mut Mutation) -> Result<osis_commit::RoleHead> {
    let mut on = m.aspects.keys().map(|k| k.0);
    let t = on.next().ok_or(Error::Misuse("an empty role commit"))?;
    if on.any(|x| x != t) {
        return Err(Error::Misuse("a role commit writes one thing"));
    }
    let mut head = match m.head.take() {
        Some(h) => h,
        // judged by its keys alone (spec/actors.md §2)
        None if m.aspects.keys().any(|k| k.1.as_str() == "succession.0") => Default::default(),
        None => tx.core.role_head(&t),
    };
    head.supersedes = std::mem::take(&mut m.supersedes);
    head.retains = std::mem::take(&mut m.retains);
    head.against.append(&mut m.against);
    head.sort();
    Ok(head)
}

/// `commit_in` for any mutation.
pub(crate) fn commit_mutation(tx: &mut Tx<'_>, mut m: Mutation) -> Result<Option<CommitId>> {
    tx.core.work.own_made += 1;
    // as whom, and at which level: the most any part of it needs
    let creates = &m.creates;
    let needs = |t: &Tid, r: Role| if creates.contains_key(t) { None } else { Some((*t, r)) };
    let resets = m.dead_resets.keys().chain(m.fresh_resets.keys()).chain(&m.sweeps);
    let mut on: Vec<(Tid, Role)> = m.aspects.keys().chain(resets).filter_map(|(t, ak)| needs(t, required_role(ak.as_str()))).collect();
    on.extend(m.purge.iter().map(|p| (*p.tid(), if p.destroys() { Role::Admin } else { Role::Write })));
    on.extend(m.purge_named.iter().map(|x| (x.1, Role::Write)));
    if let Some(undone) = m.undoes.and_then(|u| tx.core.ix.commits.get(&u)) {
        let made: BTreeSet<Tid> = undone.view.aspects.iter().filter(|a| a.ak.as_str() == CREATED.ak()).map(|a| a.tid).collect();
        on.extend(undone.view.aspects.iter().filter(|a| !made.contains(&a.tid) && a.ak.as_str() != osis_commit::retention::PURGE).map(|a| (a.tid, required_role(a.ak.as_str()))));
    }
    // (one made with an admin made beside it has that one's)
    on.extend(m.creates.values().filter_map(|r| r.mint_admin()).filter(|a| !creates.contains_key(a)).filter(|a| tx.core.role_now(a, a).is_none()).map(|a| (a, Role::Write)));
    let minted: BTreeSet<Tid> = m.creates.values().filter_map(|r| r.mint_admin()).collect();
    // (whoever makes a thing is its admin, by a key of the level that what it writes there takes)
    let made = m.aspects.keys().filter(|(t, _)| creates.contains_key(t)).map(|(_, ak)| required_role(ak.as_str()));
    let mut level = m.level.unwrap_or_else(|| on.iter().map(|x| x.1).chain(made).max().unwrap_or(Role::Write));
    on.retain(|x| !minted.contains(&x.0));
    let only = m.confined.map(|c| tx.core.behind([(c, Role::Admin)]));
    let mut node = m.author.or_else(|| minted.first().copied().filter(|a| tx.core.signs(a) >= Some(Role::Write))).or_else(|| tx.core.writer(&on, only.as_ref())).unwrap_or(tx.core.tid());
    // what one who writes may not purge as its author an admin may (spec/history.md §2)
    let purged: Vec<PurgeItem> = m.purge.iter().cloned().chain(m.purge_named.iter().filter_map(|(c, t, ak)| tx.core.purge_item(c, *t, ak.clone()))).filter(|i| !i.destroys()).collect();
    if m.level.is_none() && !crate::retention::purge::by_writing(tx.core, &purged, &node) {
        let as_admin: Vec<(Tid, Role)> = on.iter().copied().chain(purged.iter().map(|i| (*i.tid(), Role::Admin))).collect();
        let theirs = || crate::retention::purge::authors(tx.core, &purged).into_iter().filter(|a| crate::retention::purge::by_writing(tx.core, &purged, a)).map(|a| (a, Role::Admin)).collect::<BTreeMap<Tid, Role>>();
        let may = |among: &BTreeMap<Tid, Role>| among.iter().filter(|(a, _)| only.as_ref().is_none_or(|o| o.contains_key(a))).map(|(a, r)| (*a, *r)).collect::<BTreeMap<Tid, Role>>();
        match m.author {
            Some(a) => level = if tx.core.writer(&as_admin, Some(&[(a, Role::Admin)].into())).is_some() { Role::Admin } else { level },
            None => {
                if let Some(a) = tx.core.writer(&on, Some(&may(&theirs()))) {
                    node = a;
                } else if let Some(a) = tx.core.writer(&as_admin, only.as_ref()) {
                    (node, level) = (a, Role::Admin);
                }
            }
        }
    }
    let by = m.by.take().or_else(|| tx.core.signer(&node, level)).ok_or(Error::Permission { tid: on.first().map_or(node, |x| x.0), needs: level })?;
    if m.undoes.is_some() && !(m.creates.is_empty() && m.aspects.is_empty() && m.purge.is_empty() && m.purge_named.is_empty() && m.list.is_none()) {
        return Err(Error::Misuse("an undo mutation carries no other ops"));
    }
    let core_schema = Arc::new(osis_schema::core_schema().clone());
    let memory = tx.txn.is_memory();
    // made once: its record may be held ahead of the commit making it
    for (t, rec) in &m.creates {
        if tx.core.created(t).is_some_and(|r| r != rec || tx.core.carrying_record(t).next().is_some()) && !tx.core.faults.skip_writer_rules {
            return Err(Error::Misuse("thing already exists"));
        }
    }
    // a thing's record is durable: a memory commit carries none (spec/commits.md §2)
    if memory && !m.creates.is_empty() {
        return Err(Error::Misuse("a memory commit creates nothing"));
    }
    // an aspect's class is its key's `+` marker (spec/commits.md §2); tests let a local writer
    // break this, to test receivers
    if !tx.core.faults.skip_writer_rules && m.aspects.keys().any(|(_, ak)| !crate::apply::fits_class(ak, memory)) {
        return Err(Error::Misuse(if memory { "a memory commit writes ephemeral aspects only" } else { "a durable commit writes durable aspects only" }));
    }
    // a node writes only what it holds (spec/sync-set.md §2 Writing, Minting a thing): every thing
    // the commit makes, and every thing it writes not held as it writes, must be held at the
    // transaction's end; but an actor, whose key unit is had by who names it
    let unheld: Vec<Tid> = m.creates.iter().filter(|(_, r)| r.keys().is_none()).map(|x| *x.0).chain(m.aspects.keys().map(|k| k.0).filter(|t| !tx.core.ix.closure.holds(t) && !tx.core.is_actor(t))).collect();
    tx.core.work.wrote_on.extend(unheld);
    for (&t, rec) in &m.creates {
        let e = m.aspects.entry((t, Ak::new(CREATED.ak()).map_err(|_| Error::Misuse("ak"))?)).or_default();
        e.schema = Some(core_schema.clone());
        e.ops.push(PathOp { path: Vec::new(), op: Op::Set(rec.to_value()) });
        e.expires = Some(rec.expires());
    }
    let dead: Vec<(Tid, Ak)> = m.dead_resets.keys().chain(m.fresh_resets.keys()).chain(&m.sweeps).cloned().collect();
    for k in dead {
        m.aspects.entry(k).or_default();
    }
    let role_commit = m.aspects.keys().any(|(_, ak)| ak.as_str() != CREATED.ak() && is_role_aspect(ak.as_str()));
    let content = m.aspects.keys().any(|(_, ak)| ak.as_str() != CREATED.ak() && !is_role_aspect(ak.as_str()));
    if role_commit && content {
        return Err(Error::Misuse("a commit is either a content or a role commit"));
    }
    // records alone travel as a role commit: what judging roles needs, fetched first
    // (spec/commits.md §2)
    let records_only = !content && !role_commit && !m.aspects.is_empty() && m.creates.values().all(|r| r.expires().is_none());
    let destroys = m.purge.iter().any(PurgeItem::destroys);
    if destroys && (m.purge.len() > 1 || m.aspects.len() > 1 || !m.purge_named.is_empty()) && !tx.core.faults.skip_writer_rules {
        return Err(Error::Misuse("a destruction is a commit of its own"));
    }
    let kind = if role_commit || records_only || destroys { Kind::Role } else { Kind::Content };
    if kind == Kind::Content {
        let things: BTreeSet<Tid> = m.aspects.keys().map(|(t, _)| *t).collect();
        // whoever may not write is told that ahead of what else is lacking
        if !m.unchecked && !tx.core.faults.skip_writer_rules && let Some((t, r)) = on.iter().find(|(t, r)| tx.core.exists(t) && !tx.core.fork_pending(t) && tx.core.role_now(&node, t) < Some(*r)) {
            return Err(Error::Permission { tid: *t, needs: *r });
        }
        ready_to_write(tx, &m.creates, &things)?;
    }
    // stamped after the rotations it waits for
    let ts = m.ts.unwrap_or_else(|| tx.core.next_ts());
    // `created.0` expires with its record (spec/history.md §11 Destruction)
    for (&t, rec) in &m.creates {
        if rec.expires().is_some_and(|x| x <= ts.wall_ms().0) && !tx.core.faults.skip_writer_rules {
            return Err(Error::Clash(format!("{t} expires at {}, which has passed", rec.expires().unwrap_or(0))));
        }
    }
    if let Some(u) = m.undoes {
        return crate::undo::undo_in(tx, u, (by, level), m.ts, m.confined).map(Some).or_else(|e| match e {
            Error::Misuse("nothing to undo") => Ok(None),
            e => Err(e),
        });
    }
    for (c, tid, ak) in std::mem::take(&mut m.purge_named) {
        let item = tx.core.purge_item(&c, tid, ak).ok_or(Error::UnknownCommit(c))?;
        m.purge.push(item);
    }
    let role = match kind {
        Kind::Role => Some(role_head(tx, &mut m)?),
        _ => None,
    };
    let base = CommitPlan { kind, ts, form: Form::Commit, creates: std::mem::take(&mut m.creates), purge: std::mem::take(&mut m.purge), undoes: None, list: m.list.take(), by, level, role, own_cover: false };
    // the settings it writes, each read whole (checked below)
    let own: OwnSettings = m.aspects.iter().filter(|((_, ak), _)| ak.as_str() == osis_commit::retention::RETENTION).filter_map(|((t, _), am)| match am.ops.as_slice() {
        [PathOp { path, op: Op::Set(v) | Op::Replace(v) }] if path.is_empty() => Some((*t, osis_schema::core_types::retention_setting(v)?)),
        _ => None,
    }).collect();
    let mut aspects = Vec::with_capacity(m.aspects.len());
    for ((tid, ak), mut am) in std::mem::take(&mut m.aspects) {
        if !base.creates.contains_key(&tid) && !tx.core.exists(&tid) {
            return Err(Error::UnknownThing(tid));
        }
        // a `keys.0` or `secrets.0` delta is checked by the role it needs, once built (below)
        if !m.unchecked && !matches!(ak.as_str(), "keys.0" | "secrets.0") {
            let need = if destroys { Role::Admin } else { required_role(ak.as_str()) };
            check_role(tx.core, node, &|t| base.creates.get(t), &tid, need)?;
        }
        // a content write is written under the setting: one known and not held yet is waited
        // for, never read as none (`State::usable`, spec/history.md §3 The setting)
        if kind == Kind::Content && tx.core.awaits_setting(&tid) {
            return Err(Error::Permission { tid, needs: Role::Write });
        }
        let settled = {
            if let Some(o) = am.replaces {
                if !tx.core.faults.skip_writer_rules && (memory || kind != Kind::Content || !super::edits::durable_signal(&ak)) {
                    return Err(Error::Misuse("only a durable signal's fire is replaced"));
                }
                // an edit ends with its original (spec/history.md §7 Signals)
                am.expires = am.expires.or_else(|| tx.core.ix.commits.get(&o).and_then(|m| Some(m.header.ends(m.aspect(&tid, &ak)?))));
                // the original's floor (the floor of the key it came under): a
                // node granted without history after it lists the edit nowhere, as it holds no
                // version of the original (spec/history.md §7 Signals, spec/keys.md §10)
                am.original_floor = match tx.core.ix.commits.get(&o).and_then(|m| m.aspect(&tid, &ak)) {
                    Some(oai) => tx.core.part_floor(&o, oai, &tid),
                    None => 0,
                };
            }
            settle(tx.core, &own, memory, kind, ts, &tid, &ak, am.schema.as_deref(), am.replaces.is_some(), Asked { purge_by: am.purge_by, purge_on_replace: am.purge_on_replace, expires: am.expires })?
        };
        // a signal write is a whole value, history from the start (spec/history.md §7 Signals)
        if ak.signal() && !tx.core.faults.skip_writer_rules {
            if !matches!(am.ops.as_slice(), [op] if op.path.is_empty() && matches!(op.op, Op::Set(_))) || m.dead_resets.contains_key(&(tid, ak.clone())) {
                return Err(Error::Misuse("a signal is fired once per commit: one set at the root"));
            }
            // a fire is history from its own `ts`: one its setting would not keep would be in no
            // history at all
            if !memory && osis_commit::retention::keeps(governing(tx.core, &own, &tid, &ak).as_ref()) == 0 {
                return Err(Error::Misuse(FIRE_IN_NO_HISTORY));
            }
        }
        // a role commit never expires, so it creates no expiring thing
        if ak.as_str() == CREATED.ak() && !tx.core.faults.skip_writer_rules && let Some(want) = base.creates.get(&tid).map(CreationRecord::expires)
            && settled.expires != want
        {
            return Err(Error::Clash(format!("{tid} expires, and a commit of roles does not: create it in a write of its own")));
        }
        aspects.push(((tid, ak), am, settled));
    }
    // after the authority checks: a writer with no role on the mint admin is told so first
    if !m.unchecked {
        for rec in base.creates.values() {
            check_mint_admin(tx.core, rec)?;
        }
    }
    // role commits use commit form: a later commit by the same node can never void them by
    // reusing their counters; content commits write under this open's session unless asked
    // for commit form (spec/commits.md §3); expiring memory writes under its second session
    // (`Core::expiring`), and a memory commit of both in commit form (spec/crdt.md §2.1)
    let mut plan = base;
    let ends = aspects.iter().filter(|(_, _, s)| s.expires.is_some()).count();
    let mixed = memory && ends > 0 && ends < aspects.len();
    plan.form = if kind != Kind::Content || m.commit_form || mixed || plan.by.by().actor != tx.core.id.tid() { Form::Commit } else { Form::Session(if memory && ends > 0 { tx.core.expiring.nonce } else { tx.core.session.nonce }) };
    let form = plan.form;
    let mut next_ctr = 1u64;
    let mut deltas: Vec<Resolved> = Vec::new();
    for ((tid, ak), mut am, settled) in aspects {
        // a `retention^.0` delta is read alone: it writes the whole value
        if ak.as_str() == osis_commit::retention::RETENTION && !tx.core.faults.skip_writer_rules {
            for o in &mut am.ops {
                match (o.path.is_empty(), &o.op) {
                    (true, osis_crdt::Op::Set(v)) => o.op = osis_crdt::Op::Replace(v.clone()),
                    (true, osis_crdt::Op::Replace(_)) => {}
                    _ => return Err(Error::Misuse("retention^.0 is written whole")),
                }
            }
            if am.ops.len() > 1 {
                return Err(Error::Misuse("retention^.0 is written whole"));
            }
            if am.ops.iter().any(|o| matches!(&o.op, osis_crdt::Op::Replace(v) if osis_schema::core_types::retention_setting(v).is_none())) {
                return Err(Error::Misuse("retention^.0 that is no setting: a key that is no AK, or over MAX_RETENTION_ENTRIES entries"));
            }
            // an entry no write could take: a zero or endless expiry, a history bound out of range
            let bad = |q: &osis_schema::core_types::RetentionEntry| !osis_commit::retention::entry_fits(q);
            if am.ops.iter().any(|o| matches!(&o.op, osis_crdt::Op::Replace(v) if osis_schema::core_types::retention_setting(v).is_some_and(|r| r.rules.values().chain(&r.default).any(bad)))) {
                return Err(Error::Misuse("retention^.0 with an entry out of range"));
            }
        }
        let framing = match kind {
            Kind::Content => Some(framing_for(tx.core, memory, &plan.creates, &tid, settled.expires)?),
            _ => None,
        };
        // what the ops address (map keys, fields, set values: a large one by its link, as the
        // state holds it)
        let paths = match &framing {
            Some(f) => super::pages::op_paths(&am.ops, &mut |v| super::large::lookup_form(v, &f.dedup))?,
            None => super::pages::op_paths(&am.ops, &mut |v| Ok(v.clone()))?,
        };
        let lo = match form {
            Form::Commit => next_ctr,
            // a session's counters: memory rows, gone with the session
            Form::Session(n) => tx.txn.counter(&tid, &ak, &n)?,
        };
        let whole = framing.is_some() && am.ops.iter().any(|o| super::large::edits_large(o, am.schema.as_deref(), ak.as_str()));
        let attached = tx.load_for_ops(&tid, &ak, paths, &am.ops, whole)?;
        // depth counts a value as read (spec/data-model.md §5): checked before large values
        // become links, which count as leaves after
        let view = am.schema.as_ref().and_then(|s| s.view(ak.as_str()));
        let deep = |op: &PathOp| match &view {
            Some(v) => osis_crdt::out_of_profile(op, v),
            None => osis_crdt::out_of_profile(op, &AnyView),
        };
        if am.ops.iter().any(deep) {
            return Err(osis_crdt::Error::Mismatch("value nested deeper than MAX_VALUE_DEPTH or enum case above i64::MAX").into());
        }
        // large atomic values become chunk trees before the ops resolve, a memory commit's held
        // in memory (spec/data-model.md §6)
        let mut chunks = Vec::new();
        if let Some(framing) = &framing {
            chunks = super::large::chunk_ops(tx, &tid, &ak, &mut am.ops, am.schema.as_deref(), framing, &m.fresh)?;
        }
        let empty = Fragment::default();
        // map removals carry their key only where keys are public ids (spec/crdt.md §5.6)
        let keyed = osis_schema::core_types::is_role_aspect(ak.as_str());
        // a hostile writer (tests) mints a held record again: as over no state
        let remint = tx.core.faults.skip_writer_rules && ak.as_str() == CREATED.ak();
        let w = Writer::new(ts, own_source(form, node), lo).keyed_removals(keyed);
        let run = |tx: &Tx<'_>| {
            let state = if remint { &empty } else { tx.cached(&tid, &ak).unwrap_or(&empty) };
            let w = w.clone();
            match &view {
                Some(v) => run_ops(state, w, &am.ops, v),
                None => run_ops(state, w, &am.ops, &AnyView),
            }
        };
        let out = tx.run_attached(&tid, &ak, attached, run)??;
        let w2 = Writer::new(ts, own_source(form, node), lo).keyed_removals(keyed);
        let out = match (out, m.dead_resets.get(&(tid, ak.clone())).filter(|d| !d.is_empty())) {
            (o, None) => o,
            (Some((mut f, r)), Some(ds)) => {
                f.join(osis_crdt::reset_entries(&w2, ds));
                Some((f, r))
            }
            (None, Some(ds)) => Some((osis_crdt::reset_entries(&w2, ds), w2.range())),
        };
        let out = match (out, m.fresh_resets.get(&(tid, ak.clone())).filter(|k| !k.is_empty())) {
            (o, None) => o,
            (o, Some(keys)) => {
                // the counters after the delta's own creations (`lo` when it has none)
                let (mut f, mut r) = o.unwrap_or_else(|| (Fragment::default(), osis_crdt::CounterRange { lo, hi: lo }));
                let ids: Vec<(osis_crdt::Dot, Value)> = keys.iter().zip(r.hi..).map(|(k, c)| (osis_crdt::Dot::new(own_source(form, node), c), k.clone())).collect();
                r.hi = r.hi.saturating_add(u64::try_from(keys.len()).unwrap_or(u64::MAX));
                f.join(osis_crdt::reset_entries(&w2, &ids));
                Some((f, r))
            }
        };
        let out = if m.sweeps.contains(&(tid, ak.clone())) { sweep_of(tx, &tid, &ak, &w2.delta_stamp())?.map(|f| (f, w2.range())) } else { out };
        let Some((fragment, range)) = out else { continue };
        if form == Form::Commit {
            next_ctr = range.hi;
        }
        if let Some(s) = &am.schema {
            keep_schema(tx, s, false)?;
        }
        let r = Resolved { tid, ak, fragment, lo: range.lo, hi: range.hi, settled, replaces: am.replaces, original_floor: am.original_floor, snapshot: None, chunks };
        deltas.push(r);
    }
    if deltas.is_empty() && plan.purge.is_empty() {
        return Ok(None);
    }
    let id = build_and_apply(tx, plan, deltas)?;
    Ok(Some(id))
}

/// Records schema `s` as the local schema of each AK it declares, in memory and in the store
/// (`records::SCHEMAS`, one record per AK), unless the one kept has a higher revision (a stale
/// app never downgrades it) or the same one and this is a local write, not a registration
/// (`replace`). An equal one writes nothing (every open re-registers). Revisions of unrelated
/// schemas claiming one AK compare too: a collision is the convention's failure (spec/versioning.md
/// §3) and this keeps the choice deterministic. The core schema is compiled in, never kept.
pub(crate) fn keep_schema(tx: &mut Tx<'_>, s: &Arc<osis_schema::Schema>, replace: bool) -> Result<()> {
    if s.declares_core() {
        return Ok(());
    }
    let mut bytes = None;
    for ak in s.aspects.keys() {
        if let Some(k) = tx.core.schemas.get(ak)
            && (**k == **s || k.revision > s.revision || (!replace && k.revision == s.revision))
        {
            continue;
        }
        tx.core.schemas.insert(ak.clone(), s.clone());
        let b = bytes.get_or_insert_with(|| s.canonical_bytes());
        tx.txn.put_local(&[super::records::SCHEMAS, ak.as_bytes()].concat(), b, osis_store::Shred::No)?;
    }
    Ok(())
}
