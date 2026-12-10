//! Reads (notes/api.md Reads): aspect values from local state, the synthetic aspect `aspects.0`
//! (spec/data-model.md §9), `roles.0` as the role timeline's roster (spec/permissions.md §1.1) and
//! roles.

use super::{Engine, State};
use crate::error::{Error, Result};
use osis_base::{Ak, Role, Tid, Value};
use osis_crdt::Fragment;
use osis_perm::{At, Grant};
use osis_schema::RawKey;
use osis_schema::Codec;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Aspects read from the in-memory indexes, not from a state.
pub(crate) fn synthetic_ak(ak: &str) -> bool {
    matches!(ak, "aspects.0" | "roles.0")
}

fn grant_value(e: &Grant) -> Value {
    crate::apply::validity::schema_grant(e).to_value()
}

/// The value of `tid`'s `roles.0`: the roster, the walk's key grants alive now among it (the
/// record's key too, spec/data-model.md §9).
pub(crate) fn roles_value(st: &State, tid: &Tid) -> Option<Value> {
    let r = st.roster_of(tid);
    let g = st.timelines().key_grants(tid, Some(crate::flows::ts_at(st.time.now())));
    let all: Vec<(Value, Value)> = r.iter().map(|(m, e)| (Value::Weak(*m), grant_value(e))).chain(g.iter().map(|(k, e)| (k.to_value(), grant_value(e)))).collect();
    (!all.is_empty()).then(|| Value::Map(all.into_iter().collect()))
}

/// `path` with its map keys in the form the state of `tid` holds them (a large one as its link,
/// spec/data-model.md §6).
pub(crate) fn lookup_path(st: &State, tid: &Tid, path: &[osis_crdt::PathSeg]) -> Result<Vec<osis_crdt::PathSeg>> {
    let mut path = path.to_vec();
    if let Some(dedup) = st.dedup(tid) {
        for s in &mut path {
            if let osis_crdt::PathSeg::Key(k) = s {
                *k = super::large::lookup_form(k, &dedup)?;
            }
        }
    }
    Ok(path)
}

impl State {
    /// The role timeline's roster of `thing` as a read gives it: none for a thing not here.
    pub(crate) fn roster(&self, thing: &Tid) -> BTreeMap<Tid, Grant> {
        if self.exists(thing) { self.roster_of(thing) } else { BTreeMap::new() }
    }

    /// `thing`'s roster now, read on the memo clock up to the earliest `until` ahead in it, so a
    /// memo or follower reading it moves when the clock alone ends a role there, with a wake then
    /// (`Engine::clock_next`).
    pub(crate) fn roster_of(&self, thing: &Tid) -> BTreeMap<Tid, Grant> {
        self.time.at(|now| {
            let r = self.timelines().on(thing).map(|on| on.roster(At::now(crate::flows::ts_at(now)))).unwrap_or_default();
            let until = r.values().filter_map(|e| e.until).map(|u| u.0).filter(|u| *u > now).min();
            (r, until)
        })
    }

    /// `holder`'s grant on `thing` now, as `roster_of` reads it, without reading the rest.
    pub(crate) fn grant_now(&self, thing: &Tid, holder: &Tid) -> Option<Grant> {
        if !self.exists(thing) {
            return None;
        }
        self.time.at(|now| {
            let e = self.timelines().on(thing).and_then(|on| on.grant_at(holder, None)).filter(|e| e.alive_at(Some(crate::flows::ts_at(now))));
            (e, e.and_then(|e| e.until).map(|u| u.0).filter(|u| *u > now))
        })
    }
}

impl Engine {
    /// The reference index's rows naming `target` (`refs`): who holds a reference to it in a
    /// held value, on which aspect, of which kind, how many times.
    pub fn references_to(&self, target: &Tid) -> Result<Vec<super::refs::Reference>> {
        self.view()?.references_to(target)
    }

    /// Up to `n` of the reference index's rows naming `target`, on aspect `on` alone where given,
    /// after `after` (source, AK, kind; exclusive), in (AK, source, kind) order: O(n) rows read.
    pub fn references_page(&self, target: &Tid, on: Option<&Ak>, after: Option<(&Tid, &Ak, osis_base::RefKind)>, n: usize) -> Result<Vec<(Tid, Ak, osis_base::RefKind)>> {
        self.view()?.references_page(target, on, after, n)
    }

    /// Whether `source`'s value on `ak` references `target` by `kind` (the reference index's row).
    pub fn references(&self, target: &Tid, source: &Tid, ak: &Ak, kind: osis_base::RefKind) -> Result<bool> {
        self.view()?.references(target, source, ak, kind)
    }

    /// Turns `Event::References` on for this open; it stays on (as `watch_commits`).
    pub fn watch_references(&mut self) {
        self.core.refs_watched = true;
    }

    /// The reference index's rows of `source`'s values, every aspect.
    pub fn references_from(&self, source: &Tid) -> Result<Vec<super::refs::Reference>> {
        self.view()?.references_from(source)
    }

    /// The value of `(tid, ak)` as this node reads it; `None` if absent.
    pub fn get(&self, tid: &Tid, ak: &Ak) -> Result<Option<Value>> {
        self.get_within(tid, ak, None)
    }

    /// `get` holding at most `max` bytes of the state as it loads it (`pages::charge`): past
    /// that it fails `TooLarge` without loading the rest.
    pub fn get_within(&self, tid: &Tid, ak: &Ak, max: Option<usize>) -> Result<Option<Value>> {
        self.view()?.get_within(tid, ak, max)
    }

    /// The value at `path` inside `(tid, ak)` (a field, a map key, a list index, a case payload);
    /// `None` if absent. Reads only that position: a key of a large map costs O(log n) and the
    /// value there, not a read of the whole aspect.
    pub fn get_at(&self, tid: &Tid, ak: &Ak, path: &[osis_crdt::PathSeg]) -> Result<Option<Value>> {
        self.get_at_within(tid, ak, path, None)
    }

    /// `get_at` holding at most `max` bytes of the state as it loads it (`get_within`).
    pub fn get_at_within(&self, tid: &Tid, ak: &Ak, path: &[osis_crdt::PathSeg], max: Option<usize>) -> Result<Option<Value>> {
        self.view()?.get_at_within(tid, ak, path, max)
    }

    /// The visible elements `r` (by index, clamped to the length) of the text or list at `path`
    /// inside `(tid, ak)`: a string or a list; `None` if absent or not a sequence. A large
    /// sequence loads only the pages holding them (spec/crdt.md §6 placement kept per page set).
    pub fn get_range(&self, tid: &Tid, ak: &Ak, path: &[osis_crdt::PathSeg], r: std::ops::Range<usize>) -> Result<Option<Value>> {
        self.view()?.get_range(tid, ak, path, r)
    }

    /// A typed read (reader defaults, spec/versioning.md §5).
    pub fn get_typed<K: RawKey>(&self, tid: &Tid, key: &K) -> Result<Option<K::T>> {
        let ak = Ak::new(key.ak()).map_err(|_| Error::Misuse("invalid AK"))?;
        match self.get(tid, &ak)? {
            Some(v) => Ok(Some(key.decode(&v)?)),
            None => Ok(None),
        }
    }

    /// AKs present on the thing (`aspects.0`).
    pub fn aspects(&self, tid: &Tid) -> Result<Vec<Ak>> {
        self.aspects_within(tid, None)
    }

    /// `aspects`, each state read within `max` (`Judge::present`).
    pub fn aspects_within(&self, tid: &Tid, max: Option<usize>) -> Result<Vec<Ak>> {
        self.view()?.aspects_within(tid, max)
    }

    /// Whether the thing holds content: some present aspect a content write sets (not
    /// `created.0`, not role-class), durable or ephemeral. Stops at the first.
    pub fn has_content(&self, tid: &Tid) -> Result<bool> {
        self.view()?.has_content(tid)
    }

    /// The role timeline's roster of `thing` (spec/permissions.md §1.1).
    pub fn roster(&self, thing: &Tid) -> BTreeMap<Tid, Grant> {
        self.judged(|st| st.roster(thing))
    }

    /// This node's role on `tid` now (`rotation::node_role`, spec/sync-set.md §2 The node's role),
    /// at most read while its write would be refused for want of an epoch it may not make
    /// (`write::write_refused`, spec/keys.md §11 Writing).
    pub fn role_on(&mut self, tid: &Tid) -> Result<Option<Role>> {
        if !self.core.exists(tid) {
            return Ok(None);
        }
        let role = crate::rotation::node_role(&self.core, tid);
        if role < Some(Role::Write) {
            return Ok(role);
        }
        let refused = self.read(|tx| {
            let me = tx.core.tid();
            crate::engine::write::write_refused(tx, me, tid)
        })?;
        Ok(if refused { Some(Role::Read) } else { role })
    }

    /// The local state fragment of `(tid, ak)` (tests, simulator invariants).
    pub fn state(&self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>> {
        self.view()?.state(tid, ak)
    }

    /// The epochs this node holds for `tid` (its own, opened ones with their
    /// establishment, or derived from its mint admin's).
    pub fn epochs(&self, tid: &Tid) -> Option<Arc<osis_keys::ThingEpochs>> {
        self.judged(|st| st.held_epochs(tid))
    }

    /// Whether the creation record of `tid` is held here, durable or memory class.
    pub fn knows(&self, tid: &Tid) -> bool {
        self.core.exists(tid)
    }

    /// Whether `tid` was destroyed here (purged, expired or released, spec/history.md §11 Destruction): it
    /// reads as absent, its kept record and creation included.
    pub fn destroyed(&self, tid: &Tid) -> bool {
        self.core.destroyed(tid)
    }

    /// Every aspect with a held state, as `(tid, ak)` (simulator invariants).
    pub fn all_aspects(&mut self) -> Result<Vec<(Tid, Ak)>> {
        self.read(|tx| Ok(tx.txn.all_aspects()?))
    }
}

impl State {
    /// The epochs this node holds for `tid` (`Engine::epochs`).
    pub(crate) fn held_epochs(&self, tid: &Tid) -> Option<Arc<osis_keys::ThingEpochs>> {
        self.epochs(tid).or_else(|| self.ix.secrets.get(tid).map(|x| Arc::new(x.clone())))
    }
}
