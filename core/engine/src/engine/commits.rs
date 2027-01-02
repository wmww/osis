//! The commits index (`Indexes::commits`) and the `Meta` it holds per applied commit, read facet
//! by facet: a commit's fixed facts (its view, header, arrival and origin) are read by its key,
//! which moves only when the commit comes or goes; each part's hold and validity by a key of its
//! own (`Facet::Part`); the parts whole and the rest (signature verdict, repair mark) by a key
//! each. A meta in the index carries a reader of the index's stamps, and each accessor of a
//! mutable field records its facet as it is used, so a judgement of one part's body moves when
//! that part's state does, not with every other part of the commit. `View` is what is read of its header.

use super::maps::Indexed;
use super::{Dropped, DropFor, Hold, Missing, index};
use crate::events::Origin;
use osis_base::memo::{Reader, Stamps};
use imbl::{OrdMap, OrdSet};
use osis_base::{ActorId, Ak, BlobId, CommitId, Tid, Time, Ts};
use osis_commit::{Form, Header};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::Arc;

/// What the per-commit indexes (`apply::index_commit`, validity, the role filter) read of
/// a header (`View::of`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    pub ts: Ts,
    pub kind: osis_commit::Kind,
    pub form: Form,
    pub author: ActorId,
    /// The author with the keys that signed it.
    pub by: osis_base::SignedBy,
    /// A memory commit (the ephemeral marker): held in memory, never durable to node-sync,
    /// receipts or lowerings' lists.
    pub memory: bool,
    pub aspects: Vec<AspectView>,
    /// A role commit's list (`validity::header_list`; perm's adaptation reads it
    /// for lowerings); `None` on other kinds.
    pub list: Option<Arc<osis_perm::CommitList>>,
    /// It carries a request, a purge or a release (`Header::purge`; `retention::lasting`).
    pub purges: bool,
    /// The header's own-cover marker (spec/wire.md §4 field 12; `retention::others_own_cover`).
    pub own_cover: bool,
    /// It says who made it (spec/actors.md §6).
    pub made: bool,
    /// The role commits a role commit names (spec/commits.md §2).
    pub names: Vec<CommitId>,
    /// The actors whose revoke it says retains (spec/keys.md §13 Retain).
    pub retains: Vec<ActorId>,
}

/// One aspect entry as `View` keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AspectView {
    pub tid: Tid,
    pub ak: Ak,
    pub lo: u64,
    pub hi: u64,
    /// The fire it claims to replace (spec/history.md §7 Signals).
    pub replaces: Option<CommitId>,
    /// That fire's floor as its writer read it (`osis_commit::AspectEntry::original_floor`).
    pub original_floor: u64,
}

impl View {
    /// The view of `h`.
    pub fn of(h: &Header) -> View {
        // what `View::aspect` searches by (spec/wire.md §4)
        debug_assert!(h.aspects.is_sorted_by_key(|a| (a.tid, a.ak.as_str().len(), a.ak.as_str().as_bytes())), "aspects sorted");
        View {
            ts: h.ts,
            kind: h.kind,
            form: h.form,
            author: h.author(),
            by: h.by.clone(),
            memory: h.ephemeral.is_some(),
            aspects: h.aspects.iter().map(|a| AspectView { tid: a.tid, ak: a.ak.clone(), lo: a.lo, hi: a.hi, replaces: a.replaces, original_floor: a.original_floor }).collect(),
            list: if h.kind == osis_commit::Kind::Role { crate::apply::validity::header_list(h) } else { None },
            purges: !h.purge.is_empty(),
            own_cover: h.own_cover,
            made: h.inner_author.is_some(),
            names: h.role.iter().flat_map(|r| r.names()).copied().collect(),
            retains: h.role.iter().flat_map(|r| &r.retains).copied().collect(),
        }
    }

    /// The index of aspect `(tid, ak)`'s part (`osis_commit::aspect_position`).
    pub fn aspect(&self, tid: &Tid, ak: &str) -> Option<usize> {
        osis_commit::aspect_position(&self.aspects, tid, ak, |a| (&a.tid, a.ak.as_str()))
    }

    /// The indexes of its aspects on `tid` (`osis_commit::aspects_on`).
    pub fn aspects_on(&self, tid: &Tid) -> std::ops::Range<usize> {
        osis_commit::aspects_on(&self.aspects, tid, |a| &a.tid)
    }
}

/// A key of a commit's mutable state in the index's stamps (the commit ID itself stands for its
/// presence and fixed facts).
#[derive(Clone, Hash)]
enum Facet {
    /// Part `ai`'s hold and validity.
    Part(CommitId, usize),
    /// Every part's, read together (`Meta::valid`, `hold_all`, the parts by state).
    Parts(CommitId),
    /// The signature verdict, the repair mark and a request's grades.
    Rest(CommitId),
}

/// An indexed meta's reader of the index's stamps (`None` for a meta outside it: a copy, one
/// being built). A clone reads everything mutable of the original and records nothing itself.
#[derive(Default)]
struct Rec(Option<(Reader, CommitId)>);

impl Rec {
    fn read(&self, f: impl FnOnce(CommitId) -> Facet) {
        if let Some((r, c)) = &self.0 {
            r.read(&f(*c));
        }
    }
}

impl Clone for Rec {
    fn clone(&self) -> Rec {
        self.read(Facet::Parts);
        self.read(Facet::Rest);
        Rec(None)
    }
}

impl std::fmt::Debug for Rec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("..")
    }
}

/// An applied commit as the engine indexes it.
#[derive(Clone, Debug)]
pub struct Meta {
    /// What the per-commit indexes read of the header, with what this node decided of its paths.
    pub view: Arc<View>,
    pub header: Arc<Header>,
    pub received: Time,
    pub origin: Origin,
    /// An own commit a repair wrote (`Engine::relink`, spec/sync-store.md §1 Repair), with the blobs
    /// it encrypted afresh: those are never repaired by way of it (the chunks it reused are).
    repair: Option<Arc<BTreeSet<BlobId>>>,
    /// Its held signatures' verdict (`apply::signature`), kept in its record's head.
    signed: osis_commit::Signed,
    /// Validity per aspect (spec/validity.md §2).
    valid: Vec<bool>,
    /// A purge request's grades on the aspects it names, as its purges were last judged by
    /// (`retention::purge::Grades`); empty for any other commit, and for a request until judged.
    grades: Vec<crate::retention::purge::Grade>,
    /// What this node holds of each part, by part index (`Hold`).
    hold: Vec<Hold>,
    rec: Rec,
}

impl Meta {
    /// Whether this node made it, whoever it is by.
    pub(crate) fn made_here(&self) -> bool {
        self.origin == crate::events::Origin::Local
    }
    /// A commit's meta from its decoded header: parts in `missing` missing, the rest as `head`
    /// says (`Hold::stored`).
    pub(crate) fn new(header: Arc<Header>, valid: Vec<bool>, mut head: index::RecordHead, missing: BTreeSet<usize>) -> Meta {
        let hold = (0..valid.len()).map(|ai| Hold::stored(ai, &mut head, missing.contains(&ai))).collect();
        Meta::of(Arc::new(View::of(&header)), header, head.received, head.origin, head.repair.clone(), head.signed, valid, hold)
    }
    /// A meta of its fields.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn of(view: Arc<View>, header: Arc<Header>, received: Time, origin: Origin, repair: Option<Arc<BTreeSet<BlobId>>>, signed: osis_commit::Signed, valid: Vec<bool>, hold: Vec<Hold>) -> Meta {
        Meta { view, header, received, origin, repair, signed, valid, grades: Vec::new(), hold, rec: Rec::default() }
    }
    /// How many parts the commit has (fixed by its header).
    pub fn parts(&self) -> usize {
        self.hold.len()
    }
    /// Its part on aspect `(tid, ak)`.
    pub(crate) fn aspect(&self, tid: &Tid, ak: &Ak) -> Option<usize> {
        self.view.aspect(tid, ak.as_str())
    }
    /// The blobs a repair encrypted afresh, if a repair wrote it.
    pub fn repair(&self) -> Option<&Arc<BTreeSet<BlobId>>> {
        self.rec.read(Facet::Rest);
        self.repair.as_ref()
    }
    pub(crate) fn set_repair(&mut self, r: Option<Arc<BTreeSet<BlobId>>>) {
        self.repair = r;
    }
    /// Its held signatures' verdict.
    pub fn signed(&self) -> osis_commit::Signed {
        self.rec.read(Facet::Rest);
        self.signed
    }
    /// Validity per aspect, every part read.
    pub fn valid(&self) -> &[bool] {
        self.rec.read(Facet::Parts);
        &self.valid
    }
    pub(crate) fn set_valid(&mut self, v: Vec<bool>) {
        self.valid = v;
    }
    /// The grades its purges were last judged by (`grades`).
    pub(crate) fn grades(&self) -> &[crate::retention::purge::Grade] {
        self.rec.read(Facet::Rest);
        &self.grades
    }
    pub(crate) fn set_grades(&mut self, r: Vec<crate::retention::purge::Grade>) {
        self.grades = r;
    }
    pub(crate) fn valid_mut(&mut self) -> &mut Vec<bool> {
        &mut self.valid
    }
    /// What is held of each part, every part read.
    pub fn hold_all(&self) -> &[Hold] {
        self.rec.read(Facet::Parts);
        &self.hold
    }
    /// What is held of part `ai`.
    pub fn hold(&self, ai: usize) -> Option<&Hold> {
        self.rec.read(|c| Facet::Part(c, ai));
        self.hold.get(ai)
    }
    /// Whether part `ai` is valid here.
    pub(crate) fn valid_at(&self, ai: usize) -> bool {
        self.rec.read(|c| Facet::Part(c, ai));
        self.valid.get(ai).copied().unwrap_or(false)
    }
    /// Sets what is held of part `ai`.
    pub(crate) fn set_hold(&mut self, ai: usize, h: Hold) {
        if let Some(x) = self.hold.get_mut(ai) {
            *x = h;
        }
    }
    /// Whether part `ai` is held: its body or its leftover.
    pub fn holds(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Body | Hold::Leftover { .. }))
    }
    /// Whether part `ai` is held as its leftover (`Hold::Leftover`).
    pub fn stripped(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Leftover { .. }))
    }
    /// Whether part `ai` is held as a leftover none of whose own writes are gone
    /// (`Hold::Leftover::own_live`).
    pub fn own_live(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Leftover { own_live: true, .. }))
    }
    /// Whether part `ai` is held as a leftover whose own writes are gone (expired, purged), for
    /// the copies it carries: no writes of its own to keep, so no keep bounds.
    pub fn own_gone(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Leftover { own_live: false, .. }))
    }
    /// Whether part `ai` is missing (`Hold::Missing`).
    pub fn missing(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Missing(_)))
    }
    /// Why part `ai` is missing, if it is.
    pub fn missing_as(&self, ai: usize) -> Option<Missing> {
        match self.hold(ai) {
            Some(Hold::Missing(x)) => Some(*x),
            _ => None,
        }
    }
    /// What dropped part `ai` keeps, if it is dropped.
    pub fn dropped(&self, ai: usize) -> Option<&Dropped> {
        match self.hold(ai) {
            Some(Hold::Dropped(d)) => Some(d),
            _ => None,
        }
    }
    /// `dropped`, to change what it keeps.
    pub(crate) fn dropped_mut(&mut self, ai: usize) -> Option<&mut Dropped> {
        match self.hold.get_mut(ai) {
            Some(Hold::Dropped(d)) => Some(d),
            _ => None,
        }
    }
    /// Whether part `ai` is dropped.
    pub fn is_dropped(&self, ai: usize) -> bool {
        self.dropped(ai).is_some()
    }
    /// The dropped parts, by part index.
    pub fn dropped_parts(&self) -> impl Iterator<Item = (usize, &Dropped)> + '_ {
        self.hold_all().iter().enumerate().filter_map(|(ai, h)| match h {
            Hold::Dropped(d) => Some((ai, d)),
            _ => None,
        })
    }
    /// The missing parts, by part index.
    pub fn missing_parts(&self) -> impl Iterator<Item = usize> + '_ {
        self.hold_all().iter().enumerate().filter(|(_, h)| matches!(h, Hold::Missing(_))).map(|(ai, _)| ai)
    }
    /// The parts held as their leftover, by part index.
    pub fn stripped_parts(&self) -> impl Iterator<Item = usize> + '_ {
        self.hold_all().iter().enumerate().filter(|(_, h)| matches!(h, Hold::Leftover { .. })).map(|(ai, _)| ai)
    }
    /// Whether part `ai` has no body to log or keep at peers: dropped, or held as its leftover
    /// (spec/history.md §8: purged, expired).
    pub fn body_gone(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Dropped(_) | Hold::Leftover { .. }))
    }
    /// Whether part `ai` was dropped while invalid (`DropFor::Invalid`).
    pub fn dropped_invalid(&self, ai: usize) -> bool {
        self.dropped(ai).is_some_and(|d| d.why == DropFor::Invalid)
    }
}

/// The commits index: a persistent map of `Meta` (`maps`), stamped by facet (the module doc),
/// with what the running transaction changed.
pub struct Commits {
    map: OrdMap<CommitId, Arc<Meta>>,
    /// The map as the last committed transaction left it.
    base: OrdMap<CommitId, Arc<Meta>>,
    stamps: Stamps,
    /// The commits changed since, each with the place of its last change (`changes`).
    touched: OrdMap<CommitId, usize>,
    /// The aspects the commits of `touched` have parts on, each with those commits.
    on: OrdMap<(Tid, Ak), OrdSet<CommitId>>,
    /// Every change of the running transaction in order (one changed twice twice), by place:
    /// the commit and its view.
    changes: OrdMap<usize, (CommitId, Arc<View>)>,
    writes: u64,
}

impl std::fmt::Debug for Commits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.map.fmt(f)
    }
}

impl Default for Commits {
    fn default() -> Commits {
        Commits { map: OrdMap::new(), base: OrdMap::new(), stamps: Stamps::of::<Commits>().restored(), touched: OrdMap::new(), on: OrdMap::new(), changes: OrdMap::new(), writes: 0 }
    }
}

/// The same index at another point; inside a world copy, its metas read the copy's stamps.
impl Clone for Commits {
    fn clone(&self) -> Commits {
        let stamps = self.stamps.clone();
        let reattach = |m: &OrdMap<CommitId, Arc<Meta>>| -> OrdMap<CommitId, Arc<Meta>> {
            m.iter()
                .map(|(c, m)| {
                    let mut m = m.clone_raw();
                    m.rec = Rec(Some((stamps.reader(), *c)));
                    (*c, Arc::new(m))
                })
                .collect()
        };
        let (map, base) = if osis_base::copying::in_copy() { (reattach(&self.map), reattach(&self.base)) } else { (self.map.clone(), self.base.clone()) };
        Commits { map, base, stamps, touched: self.touched.clone(), on: self.on.clone(), changes: self.changes.clone(), writes: self.writes }
    }
}

impl Deref for Commits {
    type Target = OrdMap<CommitId, Arc<Meta>>;
    fn deref(&self) -> &OrdMap<CommitId, Arc<Meta>> {
        self.stamps.read_all();
        &self.map
    }
}

/// Whether two metas of one commit hold the same fixed facts (those its key stands for).
fn fixed_same(a: &Meta, b: &Meta) -> bool {
    (Arc::ptr_eq(&a.view, &b.view) || a.view == b.view) && Arc::ptr_eq(&a.header, &b.header) && a.received == b.received && a.origin == b.origin
}

impl Commits {
    /// Commit `c`'s meta (a read of its fixed facts; its accessors read the rest as used).
    pub fn get(&self, c: &CommitId) -> Option<&Meta> {
        self.stamps.read(c);
        self.map.get(c).map(|m| &**m)
    }
    pub fn contains_key(&self, c: &CommitId) -> bool {
        self.stamps.read(c);
        self.map.contains_key(c)
    }
    /// Stamps what replacing `old` by `new` at `c` moved (`added`: `c` was absent).
    fn stamp(&self, c: &CommitId, old: Option<&Meta>, new: Option<&Meta>) {
        let parts = old.map_or(0, |m| m.hold.len()).max(new.map_or(0, |m| m.hold.len()));
        match (old, new) {
            (None, None) => {}
            (Some(o), Some(n)) => {
                if !fixed_same(o, n) {
                    self.stamps.wrote(c, true);
                }
                if o.signed != n.signed || o.repair != n.repair || o.grades != n.grades {
                    self.stamps.wrote(&Facet::Rest(*c), true);
                }
                let mut any = false;
                for ai in 0..parts {
                    if o.hold.get(ai) != n.hold.get(ai) || o.valid.get(ai) != n.valid.get(ai) {
                        self.stamps.wrote(&Facet::Part(*c, ai), true);
                        any = true;
                    }
                }
                if any {
                    self.stamps.wrote(&Facet::Parts(*c), true);
                }
            }
            (o, n) => {
                let present = n.is_some();
                match present {
                    true => self.stamps.wrote_added(c, true, o.is_none()),
                    false => self.stamps.wrote_removed(c),
                }
                self.stamps.wrote(&Facet::Rest(*c), present);
                self.stamps.wrote(&Facet::Parts(*c), present);
                for ai in 0..parts {
                    self.stamps.wrote(&Facet::Part(*c, ai), present);
                }
            }
        }
    }
    /// Notes `c` changed (`view`: its view).
    fn note(&mut self, c: &CommitId, view: &Arc<View>) {
        if self.touched.insert(*c, self.changes.len()).is_none() {
            for a in &view.aspects {
                self.on.entry((a.tid, a.ak.clone())).or_default().insert(*c);
            }
        }
        self.changes.insert(self.changes.len(), (*c, view.clone()));
        self.writes += 1;
    }
    fn attach(&self, c: &CommitId, m: &mut Meta) {
        m.rec = Rec(Some((self.stamps.reader(), *c)));
    }
    pub(super) fn insert(&mut self, c: CommitId, mut m: Meta) -> Option<Meta> {
        self.stamp(&c, self.map.get(&c).map(|m| &**m), Some(&m));
        self.attach(&c, &mut m);
        let view = m.view.clone();
        let old = self.map.insert(c, Arc::new(m));
        self.note(&c, &view);
        old.map(|o| o.clone_raw())
    }
    pub(super) fn remove(&mut self, c: &CommitId) -> Option<Meta> {
        // an absent commit: nothing changes
        let old = self.map.remove(c)?;
        self.stamp(c, Some(&old), None);
        self.note(c, &old.view.clone());
        Some(old.clone_raw())
    }
    /// Changes `c`'s meta in place by `f`, if it is held.
    pub fn update(&mut self, c: &CommitId, f: impl FnOnce(&mut Meta)) {
        let Some(mut new) = self.map.get(c).map(|m| m.clone_raw()) else { return };
        f(&mut new);
        self.insert(*c, new);
    }
    /// A reader's cursor over the commits added from now on (`memo::Feed`), an undo restoring one
    /// included; one added and then undone is given too (the reader finds it absent).
    pub fn feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.stamps.feed()
    }
    /// A reader's cursor over the commits removed from now on (`memo::Removals`).
    pub fn removals(&self) -> osis_base::memo::Removals<CommitId> {
        self.stamps.removals()
    }
    /// What the running transaction changed, each commit with its meta before it.
    pub fn before(&self) -> BTreeMap<&CommitId, Option<&Meta>> {
        osis_base::costs::count("commits log entries read", self.touched.len() as u64);
        self.touched.keys().map(|c| (c, self.base.get(c).map(|m| &**m))).collect()
    }
    /// Commit `c` as it was before the running transaction.
    pub fn was(&self, c: &CommitId) -> Option<&Meta> {
        self.base.get(c).map(|m| &**m)
    }
    /// The commits the running transaction changed.
    pub fn logged(&self) -> Vec<CommitId> {
        self.touched.keys().copied().collect()
    }
    /// How many changes the running transaction made so far.
    pub fn changes_len(&self) -> usize {
        self.changes.len()
    }
    /// The commits with a part on `(tid, ak)` among the transaction's changes from the `from`th
    /// on, read from whichever is fewer, those changes or the changed commits there: a reader following one aspect reads each
    /// change once, and one of each of many aspects its own commits alone (counted as `before`'s entries).
    pub fn changed_from(&self, from: usize, tid: &Tid, ak: &Ak) -> BTreeSet<CommitId> {
        let Some(on) = self.on.get(&(*tid, ak.clone())) else { return BTreeSet::new() };
        let since = self.changes.len().saturating_sub(from);
        osis_base::costs::count("commits log entries read", since.min(on.len()) as u64);
        if on.len() < since {
            return on.iter().filter(|c| self.touched.get(*c).is_some_and(|at| *at >= from)).copied().collect();
        }
        self.changes.range(from..).filter(|(_, (_, v))| v.aspects.iter().any(|a| a.tid == *tid && a.ak == *ak)).map(|(_, x)| x.0).collect()
    }
    /// The aspects the running transaction's changed commits have parts on.
    pub fn changed_aspects(&self) -> impl Iterator<Item = &(Tid, Ak)> {
        self.on.keys()
    }
    /// Whether a commit the running transaction changed has a part on `(tid, ak)`: one lookup.
    /// Debug builds check it against the changed commits (a missed aspect reads a stale history
    /// row).
    pub fn changed_on(&self, tid: &Tid, ak: &Ak) -> bool {
        let on = self.on.contains_key(&(*tid, ak.clone()));
        #[cfg(debug_assertions)]
        {
            let scan = self.touched.keys().any(|c| self.map.get(c).into_iter().chain(self.base.get(c)).any(|m| m.aspect(tid, ak).is_some()));
            assert!(on || !scan, "the changed commits' aspects miss {tid:?} {ak:?}");
        }
        on
    }
}

impl Meta {
    /// A copy outside the index, reading nothing (the index's own upkeep).
    fn clone_raw(&self) -> Meta {
        Meta { view: self.view.clone(), header: self.header.clone(), received: self.received, origin: self.origin, repair: self.repair.clone(), signed: self.signed, valid: self.valid.clone(), grades: self.grades.clone(), hold: self.hold.clone(), rec: Rec::default() }
    }
}

impl Indexed for Commits {
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        if self.touched.is_empty() {
            return;
        }
        self.touched = OrdMap::new();
        self.on = OrdMap::new();
        self.changes = OrdMap::new();
        self.base = self.map.clone();
    }
    fn writes(&self) -> u64 {
        self.writes
    }
}
