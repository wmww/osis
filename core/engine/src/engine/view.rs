//! Committed views (notes/committed-views.md): the engine as one writer step left it, for
//! reads that never wait on the writer. A `View` holds a copy of the stamped state (`State`,
//! persistent maps: a pointer copy a field) sharing the writer's memos, cutoffs and clock, the
//! store and the held blobs as committed (`osis_store::StoreView`, `BlobView`), the stamp horizon
//! and the cutoffs' due keys at its publish. A read on it is a function of it and the time it
//! judges at, read through `Judge` as a verdict is: nothing the writer does after changes it, and
//! nothing it does writes what the writer judges by. The writer's own read methods of the same
//! names read a view of its live state, so every read has one implementation.

use super::blobs::ViewBlobs;
use super::judge::Judge;
use super::reads::Reads;
use super::{Engine, State};
use super::listing::{CommitFrom, CommitPos, CommitRow};
use crate::error::{Error, Result};
use osis_base::memo;
use osis_base::{ActorId, Ak, CommitId, Link, Role, Tid, Value};
use osis_crdt::{Fragment, PathSeg};
use osis_perm::Grant;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A committed view (the module doc), at a time: cheap to clone, shared by readers on any thread.
#[derive(Clone)]
pub struct View {
    of: Arc<Inner>,
    /// The time its reads judge at, so all of them are of one moment.
    now: u64,
}

struct Inner {
    st: State,
    store: osis_store::StoreView,
    blobs: Arc<dyn osis_store::BlobView>,
    blob_stamps: memo::Stamps,
    decoded: super::decoded::DecodedCommits,
    horizon: Arc<memo::Horizon>,
    /// The writer's time at its publish: a read judges at no earlier time (`View::now`).
    at: u64,
    /// The wall clock `View::now` reads.
    clock: Arc<dyn osis_base::Clock>,
}

impl Engine {
    /// The engine as it stands, for reads that never wait on it (the module doc). Between
    /// writer steps; it writes nothing.
    pub fn view(&self) -> Result<View> {
        self.open_check()?;
        let mut due = memo::Due::default();
        self.core.st.freeze(&mut due);
        let st = self.core.st.view_copy();
        let at = self.core.time.writer();
        let of = Inner {
            st,
            store: self.store.view()?,
            blobs: self.blobs.view()?,
            blob_stamps: self.blob_stamps.clone(),
            decoded: self.core.decoded.share(),
            horizon: memo::Horizon::publish(due),
            at,
            clock: self.clock.clone(),
        };
        Ok(View { of: Arc::new(of), now: at }.now())
    }
}

impl Engine {
    /// Moves whenever something is erased: purged, destroyed or past its expiry (notes/deletion.md, Two purposes). A view
    /// taken before still shows it.
    pub fn erased(&self) -> u64 {
        self.core.erased
    }
}

impl View {
    /// The same view read at the time it is: the later of the wall clock and the writer's time at the
    /// publish, so a state showing what the writer did at its time (an expiry, a role ending) is
    /// never judged at an earlier one, whatever the wall clock does.
    pub fn now(&self) -> View {
        View { of: self.of.clone(), now: self.of.clock.now_wall_ms().0.max(self.of.at) }
    }

    /// The same view read at the writer's time at its publish: up to then the writer acted on every end.
    pub fn published(&self) -> View {
        View { of: self.of.clone(), now: self.of.at }
    }

    /// Whether its reads fail for good, as one or the store's file failed: a new view reads again.
    pub fn failed(&self) -> bool {
        // the blobs' view is of the same file and made after it: where that failed, this one has
        self.of.store.failed()
    }

    /// The process's stamp at its publish (`memo::Horizon::stamp`).
    pub fn stamp(&self) -> u64 {
        self.of.horizon.stamp()
    }

    /// The time its reads judge at.
    pub fn time(&self) -> osis_base::Time {
        osis_base::Time(self.now)
    }

    /// The stamped state.
    pub(crate) fn st(&self) -> &State {
        &self.of.st
    }

    /// `f` judged at this view (the module doc), at its time: that scoped on this thread
    /// (inside a memo's computation, the time it judges at), memos and cutoffs read by the view
    /// rule (`memo::Horizon::read`).
    pub(crate) fn judged<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        let _j = (!memo::computing()).then(|| self.of.st.time.judging(self.now));
        self.of.horizon.read(|| f(&self.of.st))
    }

    /// `f`'s value, with what its reads here read, for a follower (`memo::Effects::put` at `stamp`).
    pub fn recorded<T>(&self, f: impl FnOnce() -> T) -> (T, memo::Recorded) {
        let _j = self.of.st.time.judging(self.now);
        memo::recorded(f)
    }

    /// Whether blob `id` is held.
    pub fn holds_blob(&self, id: &osis_base::BlobId) -> Result<bool> {
        self.read(|j| j.held_blob(id))
    }

    /// `f` on a judge over this view (`judged`): the store and blobs as committed.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&mut Judge<'_, '_>) -> Result<T>) -> Result<T> {
        let _s = osis_base::costs::span("read");
        let v = &*self.of;
        let reads = osis_store::Reads::start();
        let r = self.judged(|st| {
            v.store.read(|rows| {
                let mut blobs = ViewBlobs { view: &*v.blobs, stamps: &v.blob_stamps };
                let mut j = Judge::over(st, rows, &mut blobs, &v.decoded);
                f(&mut j)
            })
        });
        super::sound(&reads, r)
    }

    /// The node root.
    pub fn root(&self) -> Tid {
        self.of.st.root()
    }

    /// Whether the creation record of `tid` is held here, durable or memory class.
    pub fn knows(&self, tid: &Tid) -> bool {
        self.of.st.exists(tid)
    }

    /// Whether `tid` was destroyed here (`Engine::destroyed`).
    pub fn destroyed(&self, tid: &Tid) -> bool {
        self.of.st.destroyed(tid)
    }

    /// The role timeline's grants of `thing` (spec/permissions.md §1.1).
    pub fn grants(&self, thing: &Tid) -> BTreeMap<osis_base::ActorId, Grant> {
        self.judged(|st| st.grants(thing))
    }

    /// The commit that created `tid` (`Engine::creation`).
    pub fn creation(&self, tid: &Tid) -> Option<crate::Creation> {
        self.of.st.creation(tid)
    }

    /// The value of `(tid, ak)` (`Engine::get_within`): at most `max` bytes of the state loaded.
    pub fn get_within(&self, tid: &Tid, ak: &Ak, max: Option<usize>) -> Result<Option<Value>> {
        if !self.knows(tid) {
            return Ok(None);
        }
        match ak.as_str() {
            "roles.0" => Ok(self.judged(|st| super::read::roles_value(st, tid))),
            _ => self.read(|j| {
                let mut bound = max.map(super::pages::Budget::new);
                let Some(mut o) = j.open(tid, ak, &mut bound)? else { return Ok(None) };
                j.whole(tid, ak, &mut o, &mut bound)?;
                Ok(o.f.read())
            }),
        }
    }

    /// The value at `path` inside `(tid, ak)` (`Engine::get_at_within`): only that position read.
    pub fn get_at_within(&self, tid: &Tid, ak: &Ak, path: &[PathSeg], max: Option<usize>) -> Result<Option<Value>> {
        if path.is_empty() || ak.as_str() == "roles.0" {
            return Ok(self.get_within(tid, ak, max)?.and_then(|v| osis_crdt::value_at(&v, path).cloned()));
        }
        if !self.knows(tid) {
            return Ok(None);
        }
        let path = super::read::lookup_path(&self.of.st, tid, path)?;
        self.read(|j| {
            let mut bound = max.map(super::pages::Budget::new);
            let Some(mut o) = j.open(tid, ak, &mut bound)? else { return Ok(None) };
            j.ask(tid, ak, &mut o, &mut bound, |f| f.read_at(&path))
        })
    }

    /// The visible elements `r` of the text or list at `path` inside `(tid, ak)`
    /// (`Engine::get_range`).
    pub fn get_range(&self, tid: &Tid, ak: &Ak, path: &[PathSeg], r: std::ops::Range<usize>) -> Result<Option<Value>> {
        if ak.as_str() == "roles.0" || !self.knows(tid) {
            return Ok(None);
        }
        let path = super::read::lookup_path(&self.of.st, tid, path)?;
        self.read(|j| {
            let Some(mut o) = j.open(tid, ak, &mut None)? else { return Ok(None) };
            j.ask(tid, ak, &mut o, &mut None, |f| {
                let s = f.at(&path)?;
                let dots = s.visible_range(r.clone())?;
                (!dots.is_empty() || s.present()).then(|| s.read_elems(&dots)).flatten()
            })
        })
    }

    /// AKs present on the thing (`Engine::aspects`).
    pub fn aspects(&self, tid: &Tid) -> Result<Vec<Ak>> {
        if !self.knows(tid) {
            return Ok(Vec::new());
        }
        self.read(|j| {
            let mut out = Vec::new();
            for ak in j.state_aks(tid)? {
                if present(j, tid, &ak)? {
                    out.push(ak);
                }
            }
            out.sort();
            Ok(out)
        })
    }

    /// Whether the thing holds content (`Engine::has_content`).
    pub fn has_content(&self, tid: &Tid) -> Result<bool> {
        if !self.knows(tid) {
            return Ok(false);
        }
        self.read(|j| {
            for ak in j.state_aks(tid)?.iter().filter(|a| osis_schema::core_types::is_content(a.as_str())) {
                if present(j, tid, ak)? {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    /// Up to `n` of the reference index's rows naming `target` (`Engine::references_page`).
    pub fn references_page(&self, target: &Tid, on: Option<&Ak>, after: Option<(&Tid, &Ak, osis_base::RefKind)>, n: usize) -> Result<Vec<(Tid, Ak, osis_base::RefKind)>> {
        self.read(|j| super::refs::to_page(j.rows(), target, on, after, n))
    }

    /// Whether `source`'s value on `ak` references `target` by `kind` (`Engine::references`).
    pub fn references(&self, target: &Tid, source: &Tid, ak: &Ak, kind: osis_base::RefKind) -> Result<bool> {
        self.read(|j| super::refs::has(j.rows(), target, source, ak, kind))
    }

    /// The reference index's rows naming `target` (`Engine::references_to`).
    pub fn references_to(&self, target: &Tid) -> Result<Vec<super::refs::Reference>> {
        self.read(|j| super::refs::to(j.rows(), target))
    }

    /// The reference index's rows of `source`'s values (`Engine::references_from`).
    pub fn references_from(&self, source: &Tid) -> Result<Vec<super::refs::Reference>> {
        self.read(|j| super::refs::from(j.rows(), super::refs::Side::Now, source))
    }

    /// The large value `link` of `tid` names, read up to `max_len` bytes and `room` levels
    /// (`Engine::read_large_max`).
    pub fn read_large_max(&self, tid: &Tid, link: &Link, max_len: usize, room: usize) -> Result<(Value, usize)> {
        self.read(|j| super::large::read_value(j, tid, link, max_len, room))
    }

    /// This node's role on `tid` at its time (`State::node_role`), as it may use it.
    pub fn role_on(&self, tid: &Tid) -> Option<Role> {
        self.judged(|st| st.exists(tid).then(|| st.usable(tid, st.node_role(tid))).flatten())
    }

    /// The node's role on `t` by the grants held, as it may use it on a fork (`State::node_role`).
    pub fn node_role(&self, t: &Tid) -> Option<Role> {
        self.judged(|st| st.node_role(t))
    }

    /// `role` on `t` as this node can use it (`State::usable`).
    pub fn usable_role(&self, t: &Tid, role: Option<Role>) -> Option<Role> {
        self.judged(|st| st.usable(t, role))
    }

    /// The role a client `who` has on `t`, by whom it may act as.
    pub fn acting_role(&self, who: &ActorId, t: &Tid) -> Option<Role> {
        self.judged(|st| st.client_role(who, t))
    }

    /// Whether a client of this node, `who`, reads `t` here (`State::readable_by`).
    pub fn readable_by(&self, who: &ActorId, t: &Tid) -> bool {
        self.judged(|st| st.readable_by(who, t))
    }

    /// Whether this node holds `t` pending (`State::fork_pending`).
    pub fn fork_pending(&self, t: &Tid) -> bool {
        self.judged(|st| st.fork_pending(t))
    }

    /// Whether this node may grant to `a`: an actor with current keys, held here.
    pub fn grantable(&self, a: &ActorId) -> bool {
        self.judged(|st| crate::flows::grants::acting_keys_held(st, a))
    }

    /// Whether this node is `a`, or whom it acts as, with what proves it here (`Engine::shows`).
    pub fn acts_as(&self, a: &ActorId) -> bool {
        self.judged(|st| st.shows_now(a).is_some())
    }

    /// The actors of thing `a` (`Engine::actors_of`).
    pub fn actors_of(&self, a: &Tid) -> BTreeSet<ActorId> {
        self.judged(|st| st.actors_of(a))
    }

    /// The forks this node shows its user, at most `max` parties, and how many are left out (`State::forks`).
    pub fn forks(&self, max: usize) -> (Vec<Vec<crate::Taking>>, usize) {
        self.judged(|st| st.forks(max, true))
    }

    /// Whether the time this is read at is at or past `t`.
    pub fn reached(&self, t: osis_base::Time) -> bool {
        self.judged(|st| st.time.reached(t.0))
    }

    /// The links whose seed this node holds, each its actor and what is kept of it (`Engine::held_links`).
    pub fn links(&self) -> Result<Vec<(ActorId, osis_schema::core_types::KeptLink)>> {
        use osis_schema::core_types as ct;
        let ak = ct::LINK.name();
        let keep: Vec<Tid> = self.judged(|st| st.ix.aspect_things.get(&ak).into_iter().flatten().copied().collect());
        let mut out = Vec::new();
        for t in keep {
            // (one that does not read as its type is none)
            if let Some(k) = self.get_within(&t, &ak, None)?.and_then(|v| <ct::KeptLink as osis_schema::Codec>::from_value(&v).ok()) {
                out.push((osis_blob::ShareLink::actor(&osis_crypto::Secret32::from_bytes(k.seed)).1.id(), k));
            }
        }
        out.sort_by_key(|(a, _)| *a);
        out.dedup_by_key(|(a, _)| *a);
        Ok(out)
    }

    /// The node's actor.
    pub fn node_actor(&self) -> ActorId {
        self.st().me()
    }

    /// The header of an applied commit.
    pub fn header(&self, id: &CommitId) -> Option<Arc<osis_commit::Header>> {
        self.judged(|st| st.ix.commits.get(id).map(|m| m.header.clone()))
    }

    /// Who wrote held commit `id` as its author, where this node opened that (`osis_perm::InnerAuthor`).
    pub fn inner_author(&self, id: &CommitId) -> Option<osis_perm::InnerAuthor> {
        self.judged(|st| st.ix.inner_authors.get(id).cloned())
    }

    /// The aspects of `t` a held commit has a part on.
    pub fn aspects_of(&self, t: &Tid) -> Vec<Ak> {
        self.judged(|st| st.aspects_of(t).map(|(k, _)| k.1.clone()).collect())
    }

    /// A typed read (`Engine::get_typed`).
    pub fn get_typed<K: osis_schema::RawKey>(&self, tid: &Tid, key: &K) -> Result<Option<K::T>> {
        let ak = Ak::new(key.ak()).map_err(|_| Error::Misuse("invalid AK"))?;
        self.get_within(tid, &ak, None)?.map(|v| Ok(key.decode(&v)?)).transpose()
    }

    /// The places a listing walks on `aspects` (`State::places`).
    pub fn places(&self, aspects: &[(Tid, Ak)], from: CommitFrom, n: usize) -> Vec<CommitPos> {
        self.judged(|st| st.places(aspects, from, n))
    }

    /// The places of a fire and its versions (`State::version_places`).
    pub fn version_places(&self, tid: &Tid, ak: &Ak, o: &CommitId, from: CommitFrom, n: usize) -> Vec<CommitPos> {
        self.judged(|st| st.version_places(tid, ak, o, from, n))
    }

    /// The claims on a fire (`State::claims_on`).
    pub fn claims_on(&self, tid: &Tid, ak: &Ak, o: &CommitId) -> Vec<CommitId> {
        self.judged(|st| st.claims_on(tid, ak, o))
    }

    /// The held commits reverting `c`, oldest first (`State::reverters`).
    pub fn reverters(&self, c: &CommitId) -> Vec<CommitId> {
        self.judged(|st| st.reverters(c))
    }

    /// One step of a streaming read of a large value of `tid` (the API's `stream`): the next
    /// plaintext chunk of the canonical bytes `r` walks (`TreeReader::new(link, CHUNK_MIN)`),
    /// `None` at the end. Memory: one chunk plus the tree path.
    pub fn next_chunk(&self, tid: &Tid, r: &mut osis_blob::TreeReader) -> Result<Option<Vec<u8>>> {
        self.read(|j| {
            let dedup = j.st().dedup(tid).ok_or(Error::UnknownThing(*tid))?;
            let mut blobs = j.blobs();
            let mut src = osis_blob::BlobReader::new(&dedup, &mut blobs);
            Ok(r.next_chunk(&dedup, &mut src)?)
        })
    }

    /// The local state fragment of `(tid, ak)` (tests, simulator invariants).
    pub fn state(&self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>> {
        self.read(|j| j.state(tid, ak))
    }
}

/// The writer's listing reads: each of a view of its live state.
impl Engine {
    /// `State::places`.
    pub fn places(&self, aspects: &[(Tid, Ak)], from: CommitFrom, n: usize) -> Vec<CommitPos> {
        self.judged(|st| st.places(aspects, from, n))
    }

    /// `View::commit_row`.
    pub fn commit_row(&self, c: &CommitId, shown: &dyn Fn(&Tid) -> bool, budget: usize) -> Result<Option<CommitRow>> {
        self.view()?.commit_row(c, shown, budget)
    }

    /// `View::held_part`.
    pub fn held_part(&self, tid: &Tid, ak: &Ak, c: &CommitId, budget: usize) -> Result<Option<super::listing::HeldPart>> {
        self.view()?.held_part(tid, ak, c, budget)
    }

    /// `State::reverters`.
    pub fn reverters(&self, c: &CommitId) -> Vec<CommitId> {
        self.judged(|st| st.reverters(c))
    }

    /// `State::revert_reach`.
    pub fn revert_reach(&self, c: &CommitId) -> BTreeSet<(Tid, Ak)> {
        self.judged(|st| st.revert_reach(c))
    }

    /// `View::replaceable`.
    pub fn replaceable(&self, tid: &Tid, ak: &Ak, o: &CommitId, author: &ActorId) -> Result<bool> {
        self.view()?.replaceable(tid, ak, o, author)
    }

    /// `State::claims_on`.
    pub fn claims_on(&self, tid: &Tid, ak: &Ak, o: &CommitId) -> Vec<CommitId> {
        self.judged(|st| st.claims_on(tid, ak, o))
    }
}

/// Whether the state of `(tid, ak)` is present, whatever its size: what is held of it is one body as it came, or a skeleton and a
/// page at a time (notes/decode-bounds.md).
fn present(j: &mut Judge<'_, '_>, tid: &Tid, ak: &Ak) -> Result<bool> {
    let Some(mut o) = j.open(tid, ak, &mut None)? else { return Ok(false) };
    j.ask(tid, ak, &mut o, &mut None, Fragment::present)
}

const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<View>();
};
