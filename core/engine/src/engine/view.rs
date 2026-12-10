//! Committed views (notes/snapshot-reads-design.md): the engine as one writer step left it, for
//! reads that never wait on the writer. A `View` holds a copy of the stamped state (`State`,
//! persistent maps: a pointer copy a field) sharing the writer's memos, cutoffs and clock, the
//! store and the held blobs as committed (`osis_store::StoreView`, `BlobView`), the stamp horizon
//! and the cutoffs' due keys at its publish. A read on it is a function of it and the time it
//! judges at, read through `Judge` as a verdict is: nothing the writer does after changes it, and
//! nothing it does writes what the writer judges by. The writer's own read methods of the same
//! names read a view of its live state, so every read has one implementation.

use super::blobs::ViewBlobs;
use super::judge::Judge;
use super::{Engine, State};
use crate::error::{Error, Result};
use osis_base::memo;
use osis_base::{Ak, Link, Role, Tid, Value};
use osis_crdt::{Fragment, PathSeg};
use osis_perm::Grant;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A committed view (the module doc): cheap to clone, shared by readers on any thread.
#[derive(Clone)]
pub struct View(Arc<Inner>);

struct Inner {
    st: State,
    store: osis_store::StoreView,
    blobs: Arc<dyn osis_store::BlobView>,
    blob_stamps: memo::Stamps,
    decoded: super::decoded::DecodedCommits,
    horizon: Arc<memo::Horizon>,
    /// The writer's time at its publish: a read judges at no earlier time (`View::read`).
    at: u64,
    /// The wall clock reads judge at.
    clock: Arc<dyn osis_base::Clock>,
    /// `Core::sourced_elsewhere` as published.
    away: Arc<BTreeSet<Tid>>,
}

impl Engine {
    /// The engine as it stands, for reads that never wait on it (the module doc). Between
    /// writer steps; it writes nothing.
    pub fn view(&self) -> Result<View> {
        let mut due = memo::Due::default();
        self.core.st.freeze(&mut due);
        let st = self.core.st.view_copy();
        Ok(View(Arc::new(Inner {
            st,
            store: self.store.view()?,
            blobs: self.blobs.view()?,
            blob_stamps: self.blob_stamps.clone(),
            decoded: self.core.decoded.share(),
            horizon: memo::Horizon::publish(due),
            at: self.core.time.writer(),
            clock: self.clock.clone(),
            away: self.core.sourced_elsewhere.clone(),
        })))
    }
}

impl View {
    /// The time a read judges at: the later of the wall clock and the writer's time at the
    /// publish, so a state showing what the writer did at its time (an expiry, a role ending) is
    /// never judged at an earlier one, whatever the wall clock does.
    fn judging_at(&self) -> u64 {
        self.0.clock.now_wall_ms().0.max(self.0.at)
    }

    /// `f` judged at this view (the module doc), at `judging_at`: the time scoped on this thread
    /// (inside a memo's computation, the time it judges at), memos and cutoffs read by the view
    /// rule (`memo::Horizon::read`).
    fn judged<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        let _j = (!memo::computing()).then(|| self.0.st.time.judging(self.judging_at()));
        self.0.horizon.read(|| f(&self.0.st))
    }

    /// `f` on a judge over this view (`judged`): the store and blobs as committed.
    fn read<T>(&self, f: impl FnOnce(&mut Judge<'_, '_>) -> Result<T>) -> Result<T> {
        let _s = osis_base::costs::span("read");
        let v = &*self.0;
        self.judged(|st| {
            v.store.read(|rows| {
                let mut blobs = ViewBlobs { view: &*v.blobs, stamps: &v.blob_stamps };
                let mut j = Judge::over(st, rows, &mut blobs, &v.decoded);
                f(&mut j)
            })
        })
    }

    /// This node's tid.
    pub fn tid(&self) -> Tid {
        self.0.st.tid()
    }

    /// Whether the creation record of `tid` is held here, durable or memory class.
    pub fn knows(&self, tid: &Tid) -> bool {
        self.0.st.exists(tid)
    }

    /// Whether `tid` was destroyed here (`Engine::destroyed`).
    pub fn destroyed(&self, tid: &Tid) -> bool {
        self.0.st.destroyed(tid)
    }

    /// The role timeline's roster of `thing` (spec/permissions.md §1.1).
    pub fn roster(&self, thing: &Tid) -> BTreeMap<Tid, Grant> {
        self.judged(|st| st.roster(thing))
    }

    /// The role `thing` holds on `t` now as this node acts by it (`Engine::acting_role`).
    pub fn acting_role(&self, thing: &Tid, t: &Tid) -> Option<Role> {
        self.judged(|st| st.role_now(thing, t))
    }

    /// The commit that created `tid` (`Engine::creation`).
    pub fn creation(&self, tid: &Tid) -> Option<crate::Creation> {
        self.0.st.creation(tid)
    }

    /// The thing's last content change (`Engine::changed`).
    pub fn changed(&self, tid: &Tid) -> Option<crate::Creation> {
        self.0.st.changed(tid)
    }

    /// The epochs this node holds for `tid` (`Engine::epochs`).
    pub fn epochs(&self, tid: &Tid) -> Option<Arc<osis_keys::ThingEpochs>> {
        self.judged(|st| st.held_epochs(tid))
    }

    /// Whether a client of this node, `thing`, reads `t` here now (`Engine::readable_by`).
    pub fn readable_by(&self, thing: &Tid, t: &Tid) -> bool {
        !self.0.away.contains(t) && self.judged(|st| st.readable_by(thing, t))
    }

    /// `role` on `t` as this node can use it now (`Engine::usable_role`).
    pub fn usable_role(&self, t: &Tid, role: Option<Role>) -> Option<Role> {
        self.judged(|st| super::secrets::usable_role(st, t, role))
    }

    /// The value of `(tid, ak)` (`Engine::get_within`): at most `max` bytes of the state loaded.
    pub fn get_within(&self, tid: &Tid, ak: &Ak, max: Option<usize>) -> Result<Option<Value>> {
        if !self.knows(tid) {
            return Ok(None);
        }
        match ak.as_str() {
            "aspects.0" => Ok(Some(Value::Set(self.aspects_within(tid, max)?.into_iter().map(|a| Value::Str(a.as_str().to_string())).collect()))),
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
        if path.is_empty() || super::read::synthetic_ak(ak.as_str()) {
            return Ok(self.get_within(tid, ak, max)?.and_then(|v| osis_crdt::value_at(&v, path).cloned()));
        }
        if !self.knows(tid) {
            return Ok(None);
        }
        let path = super::read::lookup_path(&self.0.st, tid, path)?;
        self.read(|j| {
            let mut bound = max.map(super::pages::Budget::new);
            let Some(mut o) = j.open(tid, ak, &mut bound)? else { return Ok(None) };
            j.ensure_path(tid, ak, &mut o, &path, &mut bound)?;
            Ok(o.f.read_at(&path))
        })
    }

    /// The visible elements `r` of the text or list at `path` inside `(tid, ak)`
    /// (`Engine::get_range`).
    pub fn get_range(&self, tid: &Tid, ak: &Ak, path: &[PathSeg], r: std::ops::Range<usize>) -> Result<Option<Value>> {
        if super::read::synthetic_ak(ak.as_str()) || !self.knows(tid) {
            return Ok(None);
        }
        let path = super::read::lookup_path(&self.0.st, tid, path)?;
        self.read(|j| {
            let Some(mut o) = j.open(tid, ak, &mut None)? else { return Ok(None) };
            j.read_range(tid, ak, &mut o, &path, r)
        })
    }

    /// AKs present on the thing, each state read within `max` (`Engine::aspects_within`).
    pub fn aspects_within(&self, tid: &Tid, max: Option<usize>) -> Result<Vec<Ak>> {
        if !self.knows(tid) {
            return Ok(Vec::new());
        }
        self.read(|j| {
            let mut out = Vec::new();
            for ak in j.state_aks(tid)? {
                if present(j, tid, &ak, max)? {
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
            for ak in j.state_aks(tid)?.iter().filter(|a| osis_schema::core_types::counts_as_content(a.as_str())) {
                if present(j, tid, ak, None)? {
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
        self.read(|j| super::refs::from(j.rows(), source))
    }

    /// The large value `link` of `tid` names, read up to `max_len` bytes and `room` levels
    /// (`Engine::read_large_max`).
    pub fn read_large_max(&self, tid: &Tid, link: &Link, max_len: usize, room: usize) -> Result<(Value, usize)> {
        self.read(|j| super::large::read_value(j, tid, link, max_len, room))
    }

    /// Whether blob `id` is held (`Engine::has_blob`).
    pub fn has_blob(&self, id: &osis_base::BlobId) -> bool {
        self.read(|j| j.held_blob(id)).unwrap_or(false)
    }

    /// The local state fragment of `(tid, ak)` (tests, simulator invariants).
    pub fn state(&self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>> {
        self.read(|j| j.state(tid, ak))
    }
}

/// Whether the state of `(tid, ak)` is present, holding at most `max` of it.
fn present(j: &mut Judge<'_, '_>, tid: &Tid, ak: &Ak, max: Option<usize>) -> Result<bool> {
    let mut bound = max.map(super::pages::Budget::new);
    let Some(o) = j.open(tid, ak, &mut bound)? else { return Ok(false) };
    j.present(tid, ak, &o, bound)
}

const _: fn() = || {
    fn shared<T: Send + Sync>() {}
    shared::<View>();
};

#[allow(unused_imports)]
use Error as _;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]
    use crate::Mutation;
    use crate::local_peer::LocalPeer;
    use osis_base::{Ak, Tid, Time, Value};
    use std::sync::{Arc, Mutex};

    fn aks() -> (Ak, Ak) {
        (Ak::new("x:a.0").unwrap(), Ak::new("x:b.0").unwrap())
    }

    /// A node with one thing of its own.
    fn world() -> (LocalPeer, Tid) {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let e = &mut lp.peers[0].engine;
        let mut m = Mutation::new();
        let me = e.tid();
        let t = e.new_thing(&mut m, me);
        e.commit(m).unwrap();
        (lp, t)
    }

    /// Writes `n` on both aspects of `t` in one commit.
    fn both(e: &mut crate::Engine, t: Tid, n: i64) {
        let (a, b) = aks();
        let mut m = Mutation::new();
        m.set(t, &a, &Value::Int(n)).unwrap();
        m.set(t, &b, &Value::Int(n)).unwrap();
        e.commit(m).unwrap();
    }

    // notes/snapshot-reads-design.md, Principle: a view reads the engine as one writer step left
    // it, whatever commits after, and runs while the writer is mid-transaction holding the store
    // of blobs (its reads take no lock the writer's transaction holds). spec: none (internal).
    #[test]
    fn a_view_reads_its_step_while_the_writer_is_mid_transaction() {
        let (mut lp, t) = world();
        let e = &mut lp.peers[0].engine;
        let (a, _) = aks();
        both(e, t, 1);
        let bytes = b"a held blob".to_vec();
        let id = osis_blob::blob_id(&bytes);
        e.put_blobs(vec![(id, bytes)]).unwrap();
        let v = e.view().unwrap();
        both(e, t, 2);
        assert_eq!(v.get_within(&t, &a, None).unwrap(), Some(Value::Int(1)), "the view after a commit");
        assert_eq!(e.get(&t, &a).unwrap(), Some(Value::Int(2)));
        let other = b"another blob".to_vec();
        let oid = osis_blob::blob_id(&other);
        e.run(|tx| {
            // the transaction now holds the store of blobs' lock (`Ciphertext::begin`)
            tx.blobs.hold(&oid, other, false)?;
            let (tx_done, rx) = std::sync::mpsc::channel();
            let v = v.clone();
            std::thread::spawn(move || tx_done.send((v.has_blob(&id), v.has_blob(&oid), v.get_within(&t, &a, None).unwrap())).unwrap());
            let read = rx.recv_timeout(std::time::Duration::from_secs(30)).expect("a view's read waited on the writer");
            assert_eq!(read, (true, false, Some(Value::Int(1))));
            Ok(())
        })
        .unwrap();
    }

    // notes/snapshot-reads-design.md, Principle: reads on views published while the writer
    // commits on another thread each see one commit whole (two aspects written together read
    // alike) and never an older one than the view before. spec/commits.md §4: a commit applies
    // atomically.
    #[test]
    fn reads_on_published_views_see_whole_commits_under_concurrent_writes() {
        let (mut lp, t) = world();
        let (a, b) = (aks().0, aks().1);
        both(&mut lp.peers[0].engine, t, 0);
        let latest = Arc::new(Mutex::new(lp.peers[0].engine.view().unwrap()));
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = {
            let (latest, done) = (latest.clone(), done.clone());
            std::thread::spawn(move || {
                let (mut last, mut reads) = (0, 0u64);
                while !done.load(std::sync::atomic::Ordering::Acquire) || reads == 0 {
                    let v = latest.lock().unwrap().clone();
                    let (x, y) = (v.get_within(&t, &a, None).unwrap(), v.get_within(&t, &b, None).unwrap());
                    assert_eq!(x, y, "one commit read whole");
                    let Some(Value::Int(n)) = x else { panic!("{x:?}") };
                    assert!(n >= last, "a later view reads no older commit");
                    last = n;
                    reads += 1;
                }
                (last, reads)
            })
        };
        for n in 1..=40 {
            both(&mut lp.peers[0].engine, t, n);
            *latest.lock().unwrap() = lp.peers[0].engine.view().unwrap();
        }
        done.store(true, std::sync::atomic::Ordering::Release);
        let (last, reads) = reader.join().unwrap();
        assert!(reads > 0 && last <= 40);
    }

    // notes/engine.md, The time inside a judgement: a read judges at the later of the wall clock
    // and the writer's time of the state it reads: a role past its `until` reads as ended before
    // the writer steps, and one the writer saw end is not read back once the wall clock goes
    // back, on a view or through the engine. spec: none (internal).
    #[test]
    fn a_read_judges_no_earlier_than_the_writer_of_its_state() {
        let (mut lp, t) = world();
        let h = Tid::PUBLIC;
        let start = lp.peers[0].engine.wall();
        let until = Time(start.0 + 1_000);
        let grant = osis_schema::core_types::Grant { role: osis_base::Role::Read, until: Some(until), may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &h, &grant).unwrap();
        assert!(lp.peers[0].engine.roster(&t).contains_key(&h));
        lp.peers[0].clock.set(Time(until.0 + 1));
        let e = &lp.peers[0].engine;
        assert!(!e.view().unwrap().roster(&t).contains_key(&h), "a view past the writer's time");
        assert!(!e.roster(&t).contains_key(&h), "the engine's read past the writer's time");
        // a writer step past the `until` that acts on nothing (a finalizing removal would hide
        // the time rule)
        lp.peers[0].engine.step_to_now().unwrap();
        lp.peers[0].clock.set(start);
        let e = &lp.peers[0].engine;
        assert!(!e.view().unwrap().roster(&t).contains_key(&h), "a view");
        assert!(!e.roster(&t).contains_key(&h), "the engine's read");
    }

    // notes/snapshot-reads-design.md, Who may keep what: a read at a view decoding a commit
    // record written since keeps nothing under the record's live stamp, so the writer never takes
    // the bytes the view read (debug builds check a kept decode against the stored record at its
    // first hit). spec: none (internal).
    #[test]
    fn a_view_keeps_no_decode_of_a_record_written_since() {
        let (mut lp, t) = world();
        let (a, _) = aks();
        let e = &mut lp.peers[0].engine;
        let mut m = Mutation::new();
        m.set(t, &a, &Value::Int(1)).unwrap();
        let c1 = e.commit(m).unwrap().unwrap();
        let v = e.view().unwrap();
        // the record written again with another head (its received time)
        e.run(|tx| {
            let b = tx.get_commit(&c1)?.unwrap();
            let mut meta = tx.core.ix.commits.get(&c1).unwrap().clone();
            meta.received = osis_base::Time(meta.received.0 + 1);
            tx.core.st.ix.commits.insert(c1, meta.clone());
            tx.put_commit(&c1, &b, &meta, osis_store::Shred::No, None)
        })
        .unwrap();
        e.core.decoded.clear();
        assert!(v.read(|j| j.get_commit(&c1)).unwrap().is_some());
        assert!(e.read(|tx| tx.get_commit(&c1)).unwrap().is_some());
    }

    // notes/principles.md, Check scaling: a value read on a view does the same work whatever
    // the node holds besides (n and 10n other commits). spec: none (cost).
    #[test]
    fn a_read_on_a_view_costs_the_same_at_n_and_10n() {
        let work = |n: i64| {
            let (mut lp, t) = world();
            let e = &mut lp.peers[0].engine;
            let (a, _) = aks();
            let other = Ak::new("x:c.0").unwrap();
            both(e, t, 1);
            for i in 0..n {
                let mut m = Mutation::new();
                m.set(t, &other, &Value::Int(i)).unwrap();
                e.commit(m).unwrap();
            }
            let v = e.view().unwrap();
            v.get_within(&t, &a, None).unwrap();
            osis_base::costs::take();
            assert_eq!(v.get_within(&t, &a, None).unwrap(), Some(Value::Int(1)));
            let costs = osis_base::costs::take();
            costs.iter().filter(|c| c.0.starts_with("store") || c.0.ends_with("decode")).map(|c| (c.0, c.2)).collect::<Vec<_>>()
        };
        let (small, large) = (work(10), work(100));
        assert!(!small.is_empty(), "the read is counted");
        assert_eq!(small, large);
    }
}
