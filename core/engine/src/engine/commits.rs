//! The commits index (`Indexes::commits`) and the `Meta` it holds per applied commit, read facet
//! by facet: a commit's fixed facts (its view, header, arrival and origin) are read by its key,
//! which moves only when the commit comes or goes; each part's hold and validity by a key of its
//! own (`Facet::Part`); the parts whole and the rest (signature verdict, repair mark) by a key
//! each. A meta in the index carries a reader of the index's stamps, and each accessor of a
//! mutable field records its facet as it is used, so a judgement of one part's body moves when
//! that part's state does, not with every other part of the commit.

use super::journal::Journaled;
use super::{Dropped, DropFor, Hold, Missing, View, index};
use crate::events::Origin;
use osis_base::memo::{Reader, UndoableStamps};
use osis_base::{Ak, BlobId, CommitId, Tid, Time};
use osis_commit::Header;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Deref;
use std::sync::Arc;

/// A key of a commit's mutable state in the index's stamps (the commit ID itself stands for its
/// presence and fixed facts).
#[derive(Clone, Hash)]
enum Facet {
    /// Part `ai`'s hold and validity.
    Part(CommitId, usize),
    /// Every part's, read together (`Meta::valid`, `hold_all`, the parts by state).
    Parts(CommitId),
    /// The signature verdict and the repair mark.
    Rest(CommitId),
    /// Whether it gives anything held (`Meta::gives`), logged with itself as it moves while held
    /// (`GivesFeed`).
    Gives(CommitId),
}

/// A cursor over the held commits whose `Meta::gives` moved from now on (`Commits::gives_feed`).
#[derive(Clone)]
pub struct GivesFeed(osis_base::memo::Feed<Facet>);

impl GivesFeed {
    /// The commits whose verdict moved since the last call, each once.
    pub fn added(&mut self) -> Vec<CommitId> {
        let out: BTreeSet<CommitId> = self.0.added().into_iter().filter_map(|f| if let Facet::Gives(c) = f { Some(c) } else { None }).collect();
        out.into_iter().collect()
    }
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
    /// Validity per aspect (spec/permissions.md §5.2).
    valid: Vec<bool>,
    /// What this node holds of each part, by part index (`Hold`).
    hold: Vec<Hold>,
    /// Its grant writes give (`Core::judge_gives`): their validity, which `valid` leaves to
    /// the walk.
    grants_give: bool,
    rec: Rec,
}

impl Meta {
    /// A commit's meta from its decoded header: parts in `missing` missing, the rest as `head`
    /// says (`Hold::stored`).
    pub(crate) fn new(header: Arc<Header>, paths: Option<Arc<super::Decided>>, valid: Vec<bool>, mut head: index::RecordHead, missing: BTreeSet<usize>) -> Meta {
        let hold = (0..valid.len()).map(|ai| Hold::stored(ai, &mut head, missing.contains(&ai), false)).collect();
        Meta::of(Arc::new(View::of(&header, paths)), header, head.received, head.origin, head.repair.clone(), head.signed, valid, hold)
    }
    /// A meta of its fields.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn of(view: Arc<View>, header: Arc<Header>, received: Time, origin: Origin, repair: Option<Arc<BTreeSet<BlobId>>>, signed: osis_commit::Signed, valid: Vec<bool>, hold: Vec<Hold>) -> Meta {
        Meta { view, header, received, origin, repair, signed, valid, hold, grants_give: false, rec: Rec::default() }
    }
    /// How many parts the commit has (fixed by its header).
    pub fn parts(&self) -> usize {
        self.hold.len()
    }
    /// The part standing for the commit's body on aspect `(tid, ak)`: its one part, or of a
    /// `secrets.0` in pieces (spec/wire.md §4 Pieces) the first held valid piece, else the first
    /// held, else the first dropped, else the first. A piece held without its siblings is the
    /// body here, as a whole part is, and once dropped (as covered by a pieced snapshot's piece,
    /// spec/commits.md §5 Covered) it still is: what a node holds or held of a commit on an
    /// aspect is never judged by a piece it never got (another holder's, or the rest, which a
    /// holder of only sync never gets), which reads as still to arrive.
    pub(crate) fn aspect(&self, tid: &Tid, ak: &Ak) -> Option<usize> {
        let parts = self.aspect_parts(tid, ak);
        let first = parts.clone().next()?;
        if parts.len() == 1 {
            return Some(first);
        }
        let mut held = parts.clone().filter(|ai| self.holds(*ai));
        let Some(h) = held.next() else { return Some(parts.clone().find(|ai| self.is_dropped(*ai)).unwrap_or(first)) };
        Some(std::iter::once(h).chain(held).find(|ai| self.valid_at(*ai)).unwrap_or(h))
    }
    /// The indexes of its parts on aspect `(tid, ak)` (`View::aspect_parts`).
    pub(crate) fn aspect_parts(&self, tid: &Tid, ak: &Ak) -> std::ops::Range<usize> {
        self.view.aspect_parts(tid, ak.as_str())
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
    /// Whether it gives anything held (spec/sync-store.md §5 Peer budget: a commit known only for
    /// parts judged invalid gives nothing): a part valid here, its grant parts as
    /// `Core::judge_gives` judges them; or no part to judge.
    pub fn gives(&self) -> bool {
        self.rec.read(Facet::Parts);
        self.gives_raw()
    }
    fn gives_raw(&self) -> bool {
        self.grants_give || self.parts_give_raw()
    }
    /// Whether it gives by its parts other than grant parts: a valid one, or none to judge.
    pub(crate) fn parts_give(&self) -> bool {
        self.rec.read(Facet::Parts);
        self.parts_give_raw()
    }
    fn parts_give_raw(&self) -> bool {
        let grant = |ai: usize| self.view.aspects.get(ai).is_some_and(|a| crate::apply::validity::grant_ak(a.ak.as_str()));
        self.valid.is_empty() || self.valid.iter().enumerate().any(|(ai, v)| *v && !grant(ai))
    }
    pub(crate) fn grants_give(&self) -> bool {
        self.rec.read(Facet::Parts);
        self.grants_give
    }
    pub(crate) fn set_grants_give(&mut self, a: bool) {
        self.grants_give = a;
    }
    /// Validity per aspect, every part read.
    pub fn valid(&self) -> &[bool] {
        self.rec.read(Facet::Parts);
        &self.valid
    }
    pub(crate) fn set_valid(&mut self, v: Vec<bool>) {
        self.valid = v;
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
        matches!(self.hold(ai), Some(Hold::Body { .. } | Hold::Leftover { .. }))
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
    /// Whether held part `ai` replaces its aspect whole (`Hold::Body::whole`).
    pub fn whole(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Body { whole: true } | Hold::Leftover { whole: true, .. }))
    }
    /// Marks held part `ai` as a whole replace.
    pub(crate) fn set_whole(&mut self, ai: usize) {
        if let Some(Hold::Body { whole } | Hold::Leftover { whole, .. }) = self.hold.get_mut(ai) {
            *whole = true;
        }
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
    /// (spec/commits.md §5: purged, expired).
    pub fn body_gone(&self, ai: usize) -> bool {
        matches!(self.hold(ai), Some(Hold::Dropped(_) | Hold::Leftover { .. }))
    }
    /// Whether part `ai` was dropped while invalid (`DropFor::Invalid`).
    pub fn dropped_invalid(&self, ai: usize) -> bool {
        self.dropped(ai).is_some_and(|d| d.why == DropFor::Invalid)
    }
}

/// The commits index: a journaled map of `Meta` (each change journals the value it replaced,
/// once per transaction or step), stamped by facet (the module doc).
#[derive(Debug, Default)]
pub struct Commits {
    map: BTreeMap<CommitId, Meta>,
    stamps: UndoableStamps,
    /// Each change: the commit, its meta before, its view (a commit's own, fixed).
    log: Vec<(CommitId, Option<Meta>, Arc<View>)>,
    /// The keys `log` holds since the last mark.
    seen: BTreeSet<CommitId>,
    /// The aspects the commits `log` holds have parts on, each with its count of entries: grown
    /// and cut back with `log` (`changed_on`).
    on: BTreeMap<(Tid, Ak), usize>,
    /// Every change of the running transaction in order, one changed twice twice (`log` holds a
    /// commit once per step): `log`'s length then, the commit, its view. Cut back with `log`.
    changes: Vec<(usize, CommitId, Arc<View>)>,
}

/// A copy's metas read the copy's stamps.
impl Clone for Commits {
    fn clone(&self) -> Commits {
        let stamps = self.stamps.clone();
        let mut map = self.map.clone();
        for (c, m) in map.iter_mut() {
            m.rec = Rec(Some((stamps.reader(), *c)));
        }
        Commits { map, stamps, log: self.log.clone(), seen: self.seen.clone(), on: self.on.clone(), changes: self.changes.clone() }
    }
}

impl Deref for Commits {
    type Target = BTreeMap<CommitId, Meta>;
    fn deref(&self) -> &BTreeMap<CommitId, Meta> {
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
        self.map.get(c)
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
                if o.signed != n.signed || o.repair != n.repair {
                    self.stamps.wrote(&Facet::Rest(*c), true);
                }
                let mut any = false;
                for ai in 0..parts {
                    if o.hold.get(ai) != n.hold.get(ai) || o.valid.get(ai) != n.valid.get(ai) {
                        self.stamps.wrote(&Facet::Part(*c, ai), true);
                        any = true;
                    }
                }
                if any || o.grants_give != n.grants_give {
                    self.stamps.wrote(&Facet::Parts(*c), true);
                }
                if o.gives_raw() != n.gives_raw() {
                    self.stamps.wrote_added(&Facet::Gives(*c), true, true);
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
    /// Journals `c`'s value before this transaction's first change of it (`view`: its view).
    fn note(&mut self, c: &CommitId, old: Option<&Meta>, view: &Arc<View>) {
        if self.seen.insert(*c) {
            for a in &view.aspects {
                *self.on.entry((a.tid, a.ak.clone())).or_default() += 1;
            }
            self.log.push((*c, old.map(Meta::clone_raw), view.clone()));
        }
        self.changes.push((self.log.len(), *c, view.clone()));
    }
    fn attach(&self, c: &CommitId, m: &mut Meta) {
        m.rec = Rec(Some((self.stamps.reader(), *c)));
    }
    pub fn insert(&mut self, c: CommitId, mut m: Meta) -> Option<Meta> {
        self.stamp(&c, self.map.get(&c), Some(&m));
        self.attach(&c, &mut m);
        let view = m.view.clone();
        let mut old = self.map.insert(c, m);
        self.note(&c, old.as_ref(), &view);
        if let Some(o) = &mut old {
            o.rec = Rec::default();
        }
        old
    }
    pub fn remove(&mut self, c: &CommitId) -> Option<Meta> {
        // an absent commit: nothing changes, nothing is journaled
        let mut old = self.map.remove(c)?;
        self.stamp(c, Some(&old), None);
        self.note(c, Some(&old), &old.view.clone());
        old.rec = Rec::default();
        Some(old)
    }
    /// Changes `c`'s meta in place by `f`, if it is held.
    pub fn update(&mut self, c: &CommitId, f: impl FnOnce(&mut Meta)) {
        let Some(old) = self.map.get(c).map(Meta::clone_raw) else { return };
        let mut new = old.clone_raw();
        f(&mut new);
        self.insert(*c, new);
    }
    /// A reader's cursor over the commits added from now on (`memo::Feed`), an undo restoring one
    /// included; one added and then undone is given too (the reader finds it absent).
    pub fn feed(&self) -> osis_base::memo::Feed<CommitId> {
        self.stamps.feed()
    }
    /// A reader's cursor over the held commits whose `Meta::gives` moves from now on.
    pub fn gives_feed(&self) -> GivesFeed {
        GivesFeed(self.stamps.feed())
    }
    /// A reader's cursor over the commits removed from now on (`memo::Removals`).
    pub fn removals(&self) -> osis_base::memo::Removals<CommitId> {
        self.stamps.removals()
    }
    /// What the running transaction changed, each commit with its meta before it.
    pub fn before(&self) -> BTreeMap<&CommitId, Option<&Meta>> {
        osis_base::costs::count("commits log entries read", self.log.len() as u64);
        let mut out = BTreeMap::new();
        for (k, v, _) in &self.log {
            out.entry(k).or_insert(v.as_ref());
        }
        out
    }
    /// The commits the running transaction changed.
    pub fn logged(&self) -> Vec<CommitId> {
        let s: BTreeSet<&CommitId> = self.log.iter().map(|(k, ..)| k).collect();
        s.into_iter().copied().collect()
    }
    /// How many changes the running transaction made so far.
    pub fn changes_len(&self) -> usize {
        self.changes.len()
    }
    /// The commits with a part on `(tid, ak)` among the transaction's changes from the `from`th
    /// on: a reader following the changes reads each once (counted as `before`'s entries).
    pub fn changed_from(&self, from: usize, tid: &Tid, ak: &Ak) -> BTreeSet<CommitId> {
        let tail = self.changes.get(from..).unwrap_or_default();
        osis_base::costs::count("commits log entries read", tail.len() as u64);
        tail.iter().filter(|(_, _, v)| v.aspects.iter().any(|a| a.tid == *tid && a.ak == *ak)).map(|x| x.1).collect()
    }
    /// Whether a commit the running transaction changed has a part on `(tid, ak)`: one lookup.
    /// Debug builds check it against the log (a missed aspect reads a stale history row).
    pub fn changed_on(&self, tid: &Tid, ak: &Ak) -> bool {
        let on = self.on.contains_key(&(*tid, ak.clone()));
        #[cfg(debug_assertions)]
        {
            let scan = self.log.iter().any(|(c, old, _)| self.map.get(c).into_iter().chain(old).any(|m| m.aspect(tid, ak).is_some()));
            // one changed and gone in one step counts here alone: a date judged afresh, safe
            assert!(on || !scan, "the commits log's aspects miss {tid:?} {ak:?}");
        }
        on
    }
}

impl Meta {
    /// A copy outside the index, reading nothing (the index's own upkeep).
    fn clone_raw(&self) -> Meta {
        Meta { view: self.view.clone(), header: self.header.clone(), received: self.received, origin: self.origin, repair: self.repair.clone(), signed: self.signed, valid: self.valid.clone(), hold: self.hold.clone(), grants_give: self.grants_give, rec: Rec::default() }
    }
}

impl Journaled for Commits {
    #[cfg(test)]
    fn contents(&self) -> String {
        format!("{:?}", self.map)
    }
    type Mark = usize;
    fn name(&mut self, name: &'static str) {
        self.stamps.rename(name);
    }
    fn commit(&mut self) {
        self.log.clear();
        self.seen.clear();
        self.on.clear();
        self.changes.clear();
    }
    // a key changed after the mark is journaled again: its entry restores the value at the mark
    fn mark(&mut self) -> usize {
        if !self.seen.is_empty() {
            self.seen.clear();
        }
        self.log.len()
    }
    fn rollback_to(&mut self, m: usize) {
        // a change after the mark journaled its commit again, so the log was longer by then
        self.changes.retain(|x| x.0 <= m);
        // nothing journaled since the mark (a read): no undo stretch to open
        if self.log.len() <= m {
            return;
        }
        osis_base::memo::undoing(|| {
            self.seen.clear();
            while self.log.len() > m {
                let Some((c, old, view)) = self.log.pop() else { break };
                for a in &view.aspects {
                    let k = (a.tid, a.ak.clone());
                    if let Some(n) = self.on.get_mut(&k) {
                        *n -= 1;
                        if *n == 0 {
                            self.on.remove(&k);
                        }
                    }
                }
                self.stamp(&c, self.map.get(&c), old.as_ref());
                // what moved and moved back since the mark stamps no difference: its parts and
                // its giving are written again whatever they are now
                self.stamps.wrote(&Facet::Parts(c), old.is_some());
                self.stamps.wrote_added(&Facet::Gives(c), old.is_some(), true);
                match old {
                    Some(mut v) => {
                        self.attach(&c, &mut v);
                        self.map.insert(c, v);
                    }
                    None => {
                        self.map.remove(&c);
                    }
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Commits, Hold, Journaled, Meta};
    use crate::Mutation;
    use crate::engine::Dropped;
    use crate::local_peer::LocalPeer;
    use osis_base::memo::Effects;
    use osis_base::{Ak, CommitId, Value, Time};

    /// A held commit's meta with a part on each of two things.
    fn two_parts() -> (CommitId, Meta) {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let a = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let (t, u) = (lp.peers[0].engine.new_thing(&mut m, a), lp.peers[0].engine.new_thing(&mut m, a));
        lp.peers[0].commit(m).unwrap();
        let mut m = Mutation::new();
        for x in [t, u] {
            m.set(x, &Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        }
        let id = lp.peers[0].commit(m).unwrap().unwrap();
        let meta = lp.peers[0].engine.core.ix.commits.get(&id).unwrap().clone();
        assert_eq!(meta.parts(), 2);
        (id, meta)
    }

    /// spec/wire.md §4 Pieces: a commit's `secrets.0` in pieces, of which a holder held its own
    /// alone and dropped it, the others never got: its dropped piece stands for the body, never
    /// one still to arrive (which would read as a body not dropped).
    #[test]
    fn a_dropped_piece_stands_for_its_body_spec_wire_4() {
        let mut lp = LocalPeer::fresh(3, Time(1_700_000_000_000));
        lp.sync_all().unwrap();
        let (a, b, c) = (lp.peers[0].engine.tid(), lp.peers[1].engine.tid(), lp.peers[2].engine.tid());
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        lp.peers[0].commit(m).unwrap();
        let read = osis_schema::core_types::Grant { role: osis_base::Role::Read, until: None, may_grant: false, retain: false, floor: None };
        lp.peers[0].engine.grant(&t, &b, &read).unwrap();
        let g = *lp.peers[0].engine.grant(&t, &c, &read).unwrap().commits.last().unwrap();
        let secrets = Ak::new("secrets.0").unwrap();
        let mut meta = lp.peers[0].engine.core.ix.commits.get(&g).unwrap().clone();
        let parts: Vec<usize> = meta.aspect_parts(&t, &secrets).collect();
        assert!(parts.len() > 1, "in pieces");
        let last = *parts.last().unwrap();
        for ai in &parts {
            let h = if *ai == last { Hold::Dropped(Dropped::default()) } else { Hold::Missing(Default::default()) };
            meta.set_hold(*ai, h);
        }
        assert_eq!(meta.aspect(&t, &secrets), Some(last));
    }

    /// Settles every due key of `fx` (0: part 0's hold, 1: part 1's, 2: the fixed facts, 3: every
    /// part, 4: a copy taken), the keys due first.
    fn settle(fx: &mut Effects<u8, String>, ix: &Commits, c: &CommitId) -> Vec<u8> {
        let due = fx.due();
        for k in &due {
            fx.settle(k, || {
                let Some(m) = ix.get(c) else { return String::new() };
                match k {
                    0 => format!("{:?}", m.hold(0)),
                    1 => format!("{:?}", m.hold(1)),
                    2 => format!("{:?}", m.view.kind),
                    3 => format!("{:?}", m.valid()),
                    _ => format!("{:?}", m.clone().hold_all()),
                }
            });
        }
        due
    }

    // spec/sync.md §2, notes/engine.md (Stamps): a part's record bytes are read at its hold; read
    // mid-write, its hold saying held and its record not yet carrying it (or the reverse), the
    // reader reads the record's row too, so the record's write (here its undo) moves it.
    #[test]
    fn a_part_read_while_its_record_disagrees_moves_with_the_record() {
        let mut lp = LocalPeer::fresh(1, Time(1_700_000_000_000));
        let a = lp.peers[0].engine.tid();
        let mut m = Mutation::new();
        let t = lp.peers[0].engine.new_thing(&mut m, a);
        lp.peers[0].commit(m).unwrap();
        let mut m = Mutation::new();
        m.set(t, &Ak::new("x:a.0").unwrap(), &Value::Int(1)).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let mut fx: Effects<u8, bool> = Effects::new("record test");
        fx.want(0);
        let e = &mut lp.peers[0].engine;
        let failed = e.run(|tx| {
            tx.txn.remove_local(&crate::engine::records::commit_key(&c), osis_store::Shred::No)?;
            assert_eq!(fx.due(), vec![0]);
            fx.settle(&0, || crate::apply::held_part(tx, &c, 0).ok().flatten().is_some());
            Err::<(), _>(crate::Error::Misuse("undone"))
        });
        assert!(failed.is_err());
        assert_eq!(fx.due(), vec![0], "the record back moves what read it gone");
        let e = &mut lp.peers[0].engine;
        e.run(|tx| {
            fx.settle(&0, || crate::apply::held_part(tx, &c, 0).ok().flatten().is_some());
            Ok(())
        })
        .unwrap();
        assert!(fx.due().is_empty(), "agreeing, nothing moved");
    }

    // spec/sync.md §2 (work in proportion to change), notes/engine.md (Stamps): a commit's meta is
    // read facet by facet, so a reader of one part's hold moves when that part's state does, not
    // with the commit's other parts; the fixed facts move only as the commit comes or goes; a
    // reader of every part, or a copy, with any part.
    #[test]
    fn a_part_moves_what_read_it_alone() {
        let (c, meta) = two_parts();
        let mut ix = Commits::default();
        ix.insert(c, meta);
        ix.commit();
        let mut fx: Effects<u8, String> = Effects::new("commits test");
        for k in 0..5 {
            fx.want(k);
        }
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 1, 2, 3, 4]);
        assert!(settle(&mut fx, &ix, &c).is_empty());
        let drop = |m: &mut Meta| m.set_hold(1, Hold::Dropped(Dropped::default()));
        ix.update(&c, drop);
        assert_eq!(settle(&mut fx, &ix, &c), vec![1, 3, 4], "part 1 dropped");
        ix.update(&c, drop);
        assert!(settle(&mut fx, &ix, &c).is_empty(), "the same value again moves nothing");
        ix.update(&c, |m| m.set_valid(vec![false, true]));
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 3, 4], "part 0 invalid");
        // an undo moves what the change did, and the meta it restores reads as one in the index
        let at = ix.mark();
        ix.update(&c, |m| m.set_hold(0, Hold::Dropped(Dropped::default())));
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 3, 4]);
        ix.rollback_to(at);
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 3, 4], "undone");
        ix.update(&c, |m| m.set_hold(0, Hold::Dropped(Dropped::default())));
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 3, 4], "the restored meta's reads are recorded");
        // gone or back: every reader
        let saved = ix.remove(&c).unwrap();
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 1, 2, 3, 4], "gone");
        ix.insert(c, saved);
        assert_eq!(settle(&mut fx, &ix, &c), vec![0, 1, 2, 3, 4], "back");
        // a copy's metas read the copy
        let copy = ix.clone();
        ix.update(&c, |m| m.set_hold(1, Hold::Body { whole: false }));
        assert_eq!(settle(&mut fx, &copy, &c), vec![1, 3, 4], "settled over the copy, moved by the original");
        let mut copy = copy;
        copy.update(&c, |m| m.set_hold(1, Hold::Body { whole: true }));
        assert_eq!(settle(&mut fx, &copy, &c), vec![1, 3, 4], "moved by the copy it read");
    }
}
