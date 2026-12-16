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
use super::{Engine, State};
use crate::error::Result;
use osis_base::memo;
use osis_base::{Ak, Link, Tid, Value};
use osis_crdt::{Fragment, PathSeg};
use osis_perm::Grant;
use std::collections::BTreeMap;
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
}

impl Engine {
    /// The engine as it stands, for reads that never wait on it (the module doc). Between
    /// writer steps; it writes nothing.
    pub fn view(&self) -> Result<View> {
        self.open_check()?;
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
    pub fn roster(&self, thing: &Tid) -> BTreeMap<osis_base::Actor, Grant> {
        self.judged(|st| st.roster(thing))
    }


    /// The commit that created `tid` (`Engine::creation`).
    pub fn creation(&self, tid: &Tid) -> Option<crate::Creation> {
        self.0.st.creation(tid)
    }

    /// The thing's last content change (`Engine::changed`).
    pub fn changed(&self, tid: &Tid) -> Option<crate::Creation> {
        self.0.st.changed(tid)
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
        if ak.as_str() == "roles.0" || !self.knows(tid) {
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

    /// Whether blob `id` is held (`Engine::holds_blob`).
    pub fn has_blob(&self, id: &osis_base::BlobId) -> Result<bool> {
        self.read(|j| j.held_blob(id))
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
