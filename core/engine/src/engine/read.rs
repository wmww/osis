//! Reads (notes/api.md Reads): aspect values from local state, `roles.0` as the role timeline gives it (spec/permissions.md §1.1) and
//! roles.

use super::{Engine, State};
use crate::error::{Error, Result};
use osis_base::{Actor, Ak, Role, Tid, Value};
use osis_crdt::Fragment;
use osis_perm::Grant;
use osis_schema::RawKey;
use osis_schema::Codec;
use std::collections::BTreeMap;

/// The value of `tid`'s `roles.0`: the grants, each key actor with its public keys (spec/data-model.md §9).
pub(crate) fn roles_value(st: &State, tid: &Tid) -> Option<Value> {
    let value = |a: &Actor, e: &Grant| {
        let keys = if let Actor::Key(k) = a { st.keys_of(k).cloned() } else { None };
        osis_schema::core_types::Grant { keys, ..crate::apply::validity::schema_grant(e) }.to_value()
    };
    let all: osis_base::ValueMap = st.grants_now(tid).iter().map(|(a, e)| (a.to_value(), value(a, e))).collect();
    (!all.is_empty()).then_some(Value::Map(all))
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
    /// The role timeline's grants on `thing` as a read gives them: none for a thing not here.
    pub(crate) fn grants(&self, thing: &Tid) -> BTreeMap<Actor, Grant> {
        if self.exists(thing) { self.grants_now(thing) } else { BTreeMap::new() }
    }

    /// `thing`'s grants now.
    pub(crate) fn grants_now(&self, thing: &Tid) -> BTreeMap<Actor, Grant> {
        let mut out = BTreeMap::new();
        for (a, g) in self.timelines().on(thing).map(|on| on.actors()).unwrap_or_default() {
            // of several values the highest comes first
            if !self.expired(&a) {
                out.entry(a).or_insert(g);
            }
        }
        out
    }

    /// `actor`'s grant on `thing` now, as `grants_now` reads it, without reading the rest.
    pub(crate) fn grant_now(&self, thing: &Tid, actor: &Actor) -> Option<Grant> {
        self.exists(thing).then(|| self.grant_held(thing, actor)).flatten()
    }

    /// `grant_now`, whether or not `thing` was destroyed: who had a role on it is told of that.
    pub(crate) fn grant_held(&self, thing: &Tid, actor: &Actor) -> Option<Grant> {
        self.timelines().on(thing).and_then(|on| on.grant_at(actor, None)).filter(|_| !self.expired(actor))
    }

    /// The actors whose grant on `thing` gave a role and gives none now, as `Timeline::once_granted` has them.
    pub(crate) fn ended_on(&self, thing: &Tid) -> BTreeMap<Actor, (bool, Option<osis_perm::Point>, Role)> {
        let mut out = self.timelines().on(thing).map(|on| on.once_granted()).unwrap_or_default();
        out.retain(|a, _| self.grant_held(thing, a).is_none());
        out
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

    /// AKs present on the thing.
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

    /// The role timeline's grants of `thing` (spec/permissions.md §1.1).
    pub fn grants(&self, thing: &Tid) -> BTreeMap<Actor, Grant> {
        self.judged(|st| st.grants(thing))
    }

    /// This node's role on `tid` now (`State::node_role`), as it may use it.
    pub fn role_on(&self, tid: &Tid) -> Option<Role> {
        self.judged(|st| st.exists(tid).then(|| st.usable(tid, st.node_role(tid))).flatten())
    }

    /// The local state fragment of `(tid, ak)` (tests, simulator invariants).
    pub fn state(&self, tid: &Tid, ak: &Ak) -> Result<Option<Fragment>> {
        self.view()?.state(tid, ak)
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
