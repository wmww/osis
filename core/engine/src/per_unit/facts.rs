//! What sync judges an entry by (spec/sync-judgement.md §3-§5, spec/sync-compaction.md §1): the facts of a
//! body here, its carriers, how one held blob of a commit loses to another, whether this node may log a body,
//! and the body sealed from what is held. The must-hold rule itself is sync's. Each answers the side that
//! keeps data while it cannot be judged.

use super::bodies::{holding, reachers, strips};
use super::units::{BodyId, Entry, Form, Made};
use crate::engine::{DropFor, Engine, Hold, State};
use crate::error::Result;
use crate::sync::{BlobOf, Dup, HeldBlob, Loss, PartSet, Strip, Unit, Wrap};
use osis_base::{BlobId, CommitId, KeyId, Tid};
use osis_commit::{Envelope, Section};
use osis_crypto::{NodeRng, Secret32};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What the judgement of one body under a unit reads of this node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BodyFacts {
    /// Held requests purge every part of it.
    pub purged: bool,
    /// Written here.
    pub own: bool,
    /// Written here by a repair (`Engine::relink`): the blobs it encrypted afresh, never repaired by way of
    /// it (spec/sync-store.md §1 Repair).
    pub repair_fresh: Arc<BTreeSet<BlobId>>,
    /// Dropped here whole, and why.
    pub dropped: Option<DropFor>,
    /// No part of it is valid here, each invalid or dropped as covered, one at least invalid.
    pub invalid: bool,
    /// A role commit giving nothing held here (spec/validity.md §4).
    pub idle: bool,
    /// A delta of it is before its keep bound, or is of a key not spent.
    pub kept: bool,
    /// Wall ms from which a writer may delete it at stores once covered and dropped: `MAX_DRIFT` past the
    /// latest keep bound of its parts.
    pub peer_delete_from: u64,
    /// Covered by held valid snapshots; none while that cannot be judged. Not judged where `kept`.
    pub covered: Option<bool>,
    /// Snapshots of its aspects stamped later that this node does not hold, each with whether it was judged
    /// invalid (spec/sync-judgement.md §3 established uncovered).
    pub later_unheld: Vec<(BodyId, bool)>,
    /// A part of it counts as never received (spec/sync-judgement.md §4 Dropped bodies).
    pub missing: bool,
    /// It counts so, and is asked for by ID.
    pub asked: bool,
}

impl State {
    /// Of `parts` of `c`, those that count as never received: none this node's floor keeps from it for good
    /// (spec/sync-judgement.md §1 Sealed below the node's floor), as the blobs held of `c` name their keys.
    fn awaited_parts(&self, c: &CommitId, parts: &[usize]) -> Vec<usize> {
        let rows: Vec<Arc<BlobOf>> = self.ix.blob_parts.by().get(c).into_iter().flatten().filter_map(|b| self.ix.blob_parts.get(b).cloned()).collect();
        let Some(m) = self.ix.commits.get(c) else { return Vec::new() };
        let below = |ai: &usize| {
            let Some(t) = m.view.aspects.get(*ai).map(|a| a.tid) else { return false };
            let mut under = rows.iter().filter_map(|r| r.shut.get(ai)).peekable();
            under.peek().is_some() && under.all(|k| self.read_key(&t, k).is_none() && self.key_floor(&t, k) < self.own_floor(&t))
        };
        parts.iter().copied().filter(|ai| !below(ai)).collect()
    }
}

impl Engine {
    /// Whether a part of `parts` of `c` counts as never received: missing, or held as a leftover lacking a write
    /// no longer gone.
    fn lacks(&mut self, c: &CommitId, parts: &[usize]) -> Result<bool> {
        let parts = self.core.st.awaited_parts(c, parts);
        let Some(m) = self.core.ix.commits.get(c) else { return Ok(false) };
        if parts.iter().any(|ai| m.missing(*ai)) {
            return Ok(true);
        }
        let leftovers: Vec<usize> = parts.into_iter().filter(|ai| m.stripped(*ai)).collect();
        for ai in leftovers {
            if self.part_short(c, ai)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Whether part `ai` of `c`, held as a snapshot's leftover, lacks a write no longer gone: it counts as never
    /// received whole, read meanwhile as it is (spec/history.md §8 Falling).
    pub fn part_short(&mut self, c: &CommitId, ai: usize) -> Result<bool> {
        let Some(a) = self.core.ix.commits.get(c).and_then(|m| m.header.aspects.get(ai).cloned()) else { return Ok(false) };
        let list = self.core.ix.gone.copy_of(&(a.tid, a.ak.clone()));
        self.read(|tx| Ok(crate::retention::leftover::get(tx, &a.tid, &a.ak, c, ai)?.is_some_and(|l| l.short(list.members()))))
    }

    /// The parts of each held commit asked for that count as never received.
    #[doc(hidden)]
    pub fn parts_counting_missing(&mut self) -> BTreeMap<CommitId, BTreeSet<usize>> {
        let asked: Vec<CommitId> = self.core.ix.asks.keys().copied().collect();
        let of = |c: &CommitId| -> Vec<usize> { self.core.ix.commits.get(c).map(|m| m.missing_parts().collect()).unwrap_or_default() };
        asked.into_iter().map(|c| (c, self.core.st.awaited_parts(&c, &of(&c)).into_iter().collect::<BTreeSet<_>>())).filter(|x| !x.1.is_empty()).collect()
    }

    /// Whether blob `b`, as opened here, carries a part that counts as never received.
    pub fn blob_gives_missing(&mut self, b: &BlobId) -> Result<bool> {
        let Some(x) = self.blob_of(b) else { return Ok(false) };
        let parts: Vec<usize> = x.parts.iter().copied().collect();
        self.lacks(&x.commit, &parts)
    }

    /// `body_facts` read anew.
    pub(crate) fn body_facts_now(&mut self, u: &Unit, id: &BodyId) -> Result<BodyFacts> {
        let c = &id.commit;
        let mut f = BodyFacts { covered: Some(false), ..BodyFacts::default() };
        let (Some(b), Some(h)) = (self.unit_body(u, id)?, self.header(c)) else { return Ok(f) };
        let keeps = self.part_keeps(c)?;
        let gives = self.gives(c);
        let parts: Vec<usize> = b.parts.iter().copied().collect();
        {
            let Some(m) = self.core.ix.commits.get(c) else { return Ok(f) };
            let role = m.view.kind.is_role();
            f.own = m.origin == crate::events::Origin::Local;
            f.repair_fresh = m.repair().cloned().unwrap_or_default();
            f.idle = role && !gives;
            if !parts.is_empty() && parts.iter().all(|ai| m.dropped(*ai).is_some()) {
                f.dropped = parts.iter().find_map(|ai| m.dropped(*ai).map(|d| d.why));
            }
            // invariant: a part that could not be judged is never counted invalid (spec/commits.md §4)
            let bad = |ai: usize| m.dropped_invalid(ai) || m.holds(ai) && !m.valid_at(ai) && crate::apply::judged_invalid(&self.core, c, &h, &m.view, ai);
            let covered = |ai: usize| m.dropped(ai).is_some_and(|d| d.why == DropFor::Cover);
            let none = !role && parts.iter().any(|ai| bad(*ai)) && parts.iter().all(|ai| bad(*ai) || covered(*ai));
            // a request's header is judged by its request alone, once nothing missing may be why it fails
            let undecided = |t: &Tid| crate::apply::validity::undecided(&self.core, self.core.timelines(), c, &h, &m.view, t);
            let void = || crate::retention::purge::drops_nothing(&self.core, c, &h);
            f.invalid = match m.view.purges {
                true if parts.is_empty() => !role && void() && !h.purge.iter().any(|i| undecided(i.tid())),
                true => none && void(),
                false => none,
            };
            f.kept = parts.iter().any(|ai| keeps.get(*ai).is_some_and(|k| !self.core.time.reached(*k)));
            f.peer_delete_from = parts.iter().map(|ai| match m.dropped(*ai) {
                Some(d) => d.peer_delete_from,
                None => keeps.get(*ai).map_or(0, |k| crate::retention::bounds::peer_delete_from(*k)),
            }).max().unwrap_or(0);
        }
        // what judges others is required whatever covers its commit, and none of it drops but as spent
        if b.judges() || id.header {
            f.missing = b.lacks;
            // what a log or a peer's showing left out of one of the thing's own
            if !b.grants && u.kind != crate::sync::UnitKind::Log && h.kind.is_role() && b.form == Form::Role {
                let all: Vec<usize> = (0..h.aspects.len()).collect();
                f.missing = self.lacks(c, &all)?;
                // a holder met later may have it, and nothing waits for it: asked of each source, on every
                // connection once, for as long as it is missing
                f.asked = f.missing;
            }
            return Ok(f);
        }
        f.missing = self.lacks(c, &parts)?;
        f.asked = f.missing && !crate::waits::missing::unanswered(&self.core, c);
        f.purged = self.read(|tx| {
            for ai in &parts {
                if crate::retention::purged_by(&mut crate::engine::judge::Judge::of(tx), &h, c, *ai)?.is_none() {
                    return Ok(false);
                }
            }
            Ok(true)
        })?;
        if f.kept {
            return Ok(f);
        }
        let mut uncovered = Vec::new();
        let mut all = Some(true);
        for ai in &parts {
            // a signal's delta is never joined, so never established uncovered
            if h.aspects.get(*ai).is_none_or(|a| a.ak.signal()) {
                continue;
            }
            let this = self.part_covered(c, &h, *ai)?;
            all = all.zip(this).map(|(x, y)| x && y);
            uncovered.extend((this == Some(false)).then_some(*ai));
        }
        f.covered = all;
        if all == Some(true) {
            return Ok(f);
        }
        for a in uncovered.iter().filter_map(|ai| h.aspects.get(*ai)) {
            for x in self.core.held_snapshots(&(a.tid, a.ak.clone())).map(|x| x.1).filter(|x| x != c) {
                let Some(sm) = self.core.ix.commits.get(&x).filter(|sm| sm.header.ts > h.ts) else { continue };
                if let Some(d) = sm.aspect(&a.tid, &a.ak).and_then(|ai| sm.dropped(ai)) {
                    f.later_unheld.push((holding(&self.core, &x, &a.tid, &a.ak), d.why == DropFor::Invalid));
                }
            }
        }
        f.later_unheld.sort();
        f.later_unheld.dedup();
        Ok(f)
    }

    /// Whether held snapshots of its aspect cover delta `ai` of `c` (header `h`): none while one stamped after it
    /// cannot be judged.
    fn part_covered(&mut self, c: &CommitId, h: &osis_commit::Header, ai: usize) -> Result<Option<bool>> {
        let Some(a) = h.aspects.get(ai).filter(|a| !a.ak.signal()) else { return Ok(Some(false)) };
        // dropped as covered: covered while its chain of covers carries it, else it is missing again
        if self.core.ix.commits.get(c).is_some_and(|m| m.dropped(ai).is_some_and(|d| d.as_cover())) {
            return Ok(Some(true));
        }
        let snaps: Vec<CommitId> = self.core.held_snapshots(&(a.tid, a.ak.clone())).map(|x| x.1).filter(|x| x != c).collect();
        let mut this = Some(false);
        for x in snaps {
            match self.covered(&x, c, &a.tid, &a.ak)? {
                Some(true) => return Ok(Some(true)),
                None if self.header(&x).is_none_or(|sh| sh.ts > h.ts) => this = None,
                _ => {}
            }
        }
        Ok(this)
    }

    /// The carriers of `id` under `u`, taken as covered (spec/sync-compaction.md §1 Carriers): per part, the
    /// bodies of the snapshots carrying it. One of each must be held where the body leaves. Asked only there: it
    /// moves with every snapshot extending a chain of covers.
    pub fn carriers(&mut self, u: &Unit, id: &BodyId) -> Result<Vec<BTreeSet<BodyId>>> {
        let c = &id.commit;
        let (Some(b), Some(h)) = (self.unit_body(u, id)?, self.header(c)) else { return Ok(Vec::new()) };
        let mut out = Vec::new();
        for ai in &b.parts {
            let Some(a) = h.aspects.get(*ai) else { continue };
            let dropped = self.core.ix.commits.get(c).is_some_and(|m| m.dropped(*ai).is_some_and(|d| d.as_cover()));
            let covering: BTreeSet<CommitId> = if dropped {
                let carries = |x: &CommitId| self.core.ix.commits.get(x).is_some_and(|sm| sm.view.kind.is_compaction() && sm.aspect(&a.tid, &a.ak).is_some_and(|sai| sm.valid_at(sai) && !sm.is_dropped(sai) && !sm.missing(sai)));
                crate::retention::coverers(&self.core, c, *ai).into_iter().filter(|x| carries(x)).collect()
            } else {
                let mut covering = BTreeSet::new();
                for x in self.core.held_snapshots(&(a.tid, a.ak.clone())).map(|x| x.1).filter(|x| x != c).collect::<Vec<_>>() {
                    if self.covered(&x, c, &a.tid, &a.ak)? == Some(true) {
                        covering.insert(x);
                    }
                }
                covering
            };
            if !covering.is_empty() {
                out.push(covering.iter().map(|x| holding(&self.core, x, &a.tid, &a.ak)).collect());
            }
        }
        Ok(out)
    }

    /// The deltas of `b` only a blob carries (spec/sync-judgement.md §3 Per blob, §4 Neither): kept or holding a
    /// live write, and covered by no snapshot; all of what judges others. None while that is not established.
    fn blob_only(&mut self, b: &Entry) -> Result<Option<PartSet>> {
        if b.judges() {
            return Ok(Some(b.parts.clone()));
        }
        let c = &b.commit;
        let Some(h) = self.header(c) else { return Ok(None) };
        let keeps = self.part_keeps(c)?;
        let mut out = PartSet::new();
        for ai in &b.parts {
            let Some(a) = h.aspects.get(*ai) else { continue };
            let kept = keeps.get(*ai).is_some_and(|k| !self.core.time.reached(*k));
            if !kept && !self.delta_live(c, &a.tid, &a.ak)? {
                continue;
            }
            match self.part_covered(c, &h, *ai)? {
                None => return Ok(None),
                Some(true) => {}
                Some(false) => drop(out.insert(*ai)),
            }
        }
        Ok(Some(out))
    }

    /// The entry blob `b` is of under `u`: none for one not opened or sealed here.
    pub fn blob_body(&self, u: &Unit, b: &BlobId) -> Option<BodyId> {
        self.core.ix.blob_parts.get(b).map(|x| {
            // a log has one entry per role commit, whatever it shows of it
            let logged = x.role.is_some_and(|t| t != u.tid || u.kind == crate::sync::UnitKind::Log);
            BodyId { commit: x.commit, ends: x.ends, header: x.ais.is_empty() && !logged, grants: x.alone && x.role != Some(u.tid) }
        })
    }

    /// Whether blob `b` is a log of `e`, an entry of its commit: of its kind, and holding each part of it that does
    /// not strip here. A copy may hold more: what its logger judged its own to show.
    pub fn holds_entry(&self, e: &Entry, b: &BlobId) -> bool {
        let Some(row) = self.core.ix.blob_parts.get(b).filter(|r| r.commit == e.commit) else { return false };
        let gone = |ai: &usize| self.core.ix.commits.get(&row.commit).is_some_and(|m| strips(m, *ai));
        row.of_kind(e.copy()) && e.parts.iter().filter(|ai| !gone(ai)).all(|ai| row.parts.contains(ai))
    }

    /// spec/sync-judgement.md §4 Neither: what a delete took of `id` under `u` is neither logged nor relayed while
    /// the blobs of its commit held `there` carry each delta of it only a blob carries, and no held request that
    /// could purge it names a delta of it without dropping it.
    pub fn neither(&mut self, u: &Unit, id: &BodyId, there: &BTreeSet<BlobId>) -> Result<bool> {
        let Some(e) = self.unit_body(u, id)? else { return Ok(false) };
        if e.judges() || id.header {
            return Ok(false);
        }
        let carries = |x: &BlobId| self.core.ix.blob_parts.get(x).filter(|p| p.commit == id.commit && p.of_kind(e.copy()) && !self.blob_gone(x)).map(|p| p.parts.clone());
        let held: PartSet = there.iter().filter_map(carries).flatten().collect();
        // a blob there holding the whole body carries what only a blob carries, whatever that is
        if !e.parts.is_subset(&held) && !self.blob_only(&e)?.is_some_and(|only| only.is_subset(&held)) {
            return Ok(false);
        }
        let parts: Vec<usize> = e.parts.iter().copied().collect();
        Ok(!self.named_by_a_fallen_purge(&id.commit, &parts)?)
    }

    /// The ground marks of `c`'s aspects and their things, summed (spec/sync-judgement.md §5).
    pub fn body_ground_mark(&mut self, c: &CommitId) -> u64 {
        let Some(h) = self.header(c) else { return 0 };
        h.aspects.iter().map(|a| self.ground_mark(&a.tid, &a.ak)).fold(0u64, u64::saturating_add)
    }

    /// Held blob `b` as a strip leaves it (`blob_gone`): what a delete of it at a store waits for. None unless it
    /// is gone here.
    pub fn strip_of(&self, b: &BlobId) -> Option<Strip> {
        let x = self.core.ix.blob_parts.get(b).filter(|_| self.blob_gone(b))?;
        let m = self.core.ix.commits.get(&x.commit)?;
        let live = x.parts.iter().copied().filter(|ai| m.holds(*ai) && !m.body_gone(*ai)).collect();
        let (mut covers, mut from) = (Vec::new(), 0);
        for (ai, d) in x.parts.iter().filter_map(|ai| Some((*ai, m.dropped(*ai)?))).filter(|(_, d)| d.as_cover()) {
            let r = reachers(&self.core, &x.commit, m, ai);
            if !r.is_empty() {
                covers.push(r);
                from = from.max(d.peer_delete_from);
            }
        }
        Some(Strip { live, covers, from })
    }

    /// How held blob `b` of entry `e` under a unit loses to held blob `o` of it (spec/sync-judgement.md §3 Per
    /// blob); `stands`: whether each may stand as the entry's log.
    pub fn blob_loses(&mut self, e: &Entry, b: &BlobId, o: &BlobId, stands: (bool, bool)) -> Result<Option<Loss>> {
        let (Some(x), Some(y)) = (self.core.ix.blob_parts.get(b).cloned(), self.core.ix.blob_parts.get(o).cloned()) else { return Ok(None) };
        if o == b || y.commit != x.commit || x.ends != y.ends || self.blob_gone(b) || self.blob_gone(o) {
            return Ok(None);
        }
        let dup = Dup { id: b, parts: &x.parts, sealed: &x.sealed, copy: x.copy }.duplicate_of(&Dup { id: o, parts: &y.parts, sealed: &y.sealed, copy: y.copy }, e.copy());
        if !y.of_kind(x.copy) {
            return Ok((stands.1 && dup).then_some(Loss::Spare));
        }
        let Some(m) = self.core.ix.commits.get(&x.commit) else { return Ok(None) };
        if x.parts.iter().any(|ai| m.holds(*ai) && !strips(m, *ai) && !y.parts.contains(ai)) {
            return Ok(None);
        }
        let more = x.parts.is_subset(&y.parts) && y.parts.len() > x.parts.len() && x.sealed.is_subset(&y.sealed);
        if more && x.of_kind(e.copy()) && let Some(only) = self.blob_only(e)? && y.parts.difference(&x.parts).any(|ai| only.contains(ai)) {
            return Ok(Some(Loss::Needed));
        }
        let same = y.parts == x.parts && y.sealed == x.sealed;
        Ok((stands.1 && (dup || !x.sealed.is_subset(&y.sealed) || same && !stands.0)).then_some(Loss::Spare))
    }

    // ---- logging ----

    /// The keys of `t` an entry's wrap under a unit of it may be tried with now: what a blob kept shut waits on.
    pub fn unit_keys(&self, t: &Tid) -> BTreeSet<KeyId> {
        self.judged(|st| st.read_keys_of(t).into_iter().map(|x| x.0).chain(st.opened(t).map(|x| x.0)).collect())
    }

    /// Blob `b`'s key and order by its wrap under `u`, where a key held opens it.
    fn unwrap_at(&self, u: &Unit, b: &BlobId, wrap: &Wrap) -> Option<(Secret32, u64)> {
        let secrets = self.judged(|st| st.unit_secrets(&u.tid));
        let (_, key) = osis_blob::unwrap_any(secrets.iter().map(|x| &x.0), b, wrap)?;
        Some((key, osis_blob::wrap_order(secrets.iter().map(|x| &x.0), b, wrap)?))
    }

    /// Tests only: the key of blob `b` under `u`, the secret its wrap opened by, and its order.
    #[doc(hidden)]
    pub fn unwrap_entry(&self, u: &Unit, b: &BlobId, wrap: &Wrap) -> Option<(Secret32, Secret32, u64)> {
        let secrets = self.judged(|st| st.unit_secrets(&u.tid));
        let (by, _) = osis_blob::unwrap_any(secrets.iter().map(|x| &x.0), b, wrap)?;
        let (key, order) = self.unwrap_at(u, b, wrap)?;
        Some((key, secrets.get(by?)?.0.clone(), order))
    }

    /// The fetch order of blob `b` under `u` by its wrap, where a key held opens it (spec/crypto.md §4).
    pub fn entry_order(&self, u: &Unit, b: &BlobId, wrap: &Wrap) -> Option<u64> {
        self.unwrap_at(u, b, wrap).map(|x| x.1)
    }

    /// Whether `wrap` of blob `b` is one for `u` here (spec/sync-judgement.md §4 The log): its readers open it by
    /// their keys as this node reads them. One under a key that counts no more, as one made on the side of a fork
    /// this node is not on, is none.
    pub fn wrap_for(&self, u: &Unit, b: &BlobId, wrap: &Wrap) -> bool {
        if wrap.is_open() {
            return true;
        }
        self.judged(|st| {
            let secrets = st.unit_secrets(&u.tid);
            let Some((i, _)) = osis_blob::unwrap_any(secrets.iter().map(|x| &x.0), b, wrap) else { return true };
            i.and_then(|i| secrets.get(i)).is_none_or(|(_, k)| k.is_none_or(|k| st.key_counts(&u.tid, &k)))
        })
    }

    /// Held blob `b`'s wrap for entry `e` of `u`, from its wrap under `from` (spec/sync-judgement.md §4 Own store:
    /// verbatim). None where none may be made, or `b` is no blob `u` may share: a shared one for a shared body, a
    /// role commit's copy of exactly the parts this node judges `u` to show.
    pub fn rewrap(&mut self, e: &Entry, b: &BlobId, from: &Unit, wrap: &Wrap, u: &Unit) -> Result<Option<Wrap>> {
        let Some(row) = self.core.ix.blob_parts.get(b).filter(|x| x.commit == e.commit && x.ends == e.ends).cloned() else { return Ok(None) };
        let fits = if e.copy() { e.judges() && row.copy && row.parts == e.parts && row.sealed.is_empty() } else { row.of_kind(false) };
        if !fits || !self.holds_entry(e, b) || !self.passes_to(u, &Entry { parts: row.parts.clone(), ..e.clone() }) {
            return Ok(None);
        }
        let Some((key, order)) = self.unwrap_at(from, b, wrap) else { return Ok(None) };
        self.wrap(u, e.form, b, &key, order)
    }

    /// Whether this node may log entry `id` under `u` now (spec/sync-judgement.md §3 Loggable): as a held blob
    /// passed on, or afresh. `held`: the blobs of its commit whose bytes are held.
    pub fn may_log(&mut self, u: &Unit, id: &BodyId, held: &[BlobId]) -> Result<bool> {
        let Some(e) = self.unit_body(u, id)? else { return Ok(false) };
        if e.grants && e.lacks {
            return Ok(false);
        }
        if e.form == Form::Role {
            return Ok(true);
        }
        if !self.judged(|st| st.may_encrypt(&u.tid)) {
            return Ok(false);
        }
        if e.judges() || id.header {
            return Ok(true);
        }
        let Some(h) = self.header(&id.commit) else { return Ok(false) };
        let rows: Vec<Arc<BlobOf>> = held.iter().filter_map(|b| self.blob_of(b)).filter(|x| x.commit == id.commit && x.ends == id.ends && !x.copy).collect();
        for (b, row) in held.iter().filter_map(|b| Some((b, self.blob_of(b)?))) {
            if row.commit == id.commit && row.ends == id.ends && !e.copy() && !row.copy && self.holds_entry(&e, b) && !self.blob_gone(b) && self.passes_to(u, &Entry { parts: row.parts.clone(), ..e.clone() }) {
                return Ok(true);
            }
        }
        if !self.passes_to(u, &e) {
            return Ok(false);
        }
        Ok(self.judged(|st| {
            let Some(m) = st.ix.commits.get(&id.commit) else { return false };
            let mut by: BTreeMap<Tid, Vec<usize>> = BTreeMap::new();
            for ai in e.parts.iter().filter(|ai| !strips(m, **ai)) {
                // held as a body, or opened in a held blob
                if !matches!(m.hold(*ai), Some(Hold::Body)) && !rows.iter().any(|r| r.parts.contains(ai)) {
                    return false;
                }
                by.entry(h.aspects.get(*ai).map_or(u.tid, |a| a.tid)).or_default().push(*ai);
            }
            let verbatim = |ais: &[usize]| ais.iter().all(|ai| rows.iter().any(|r| r.parts.contains(ai) && !r.parts.iter().any(|x| h.aspects.get(*x).map(|a| a.tid) == h.aspects.get(*ai).map(|a| a.tid) && strips(m, *x))));
            by.iter().all(|(t, ais)| e.copy() || verbatim(ais) || st.sealing_key(&id.commit, ais, t).is_some())
        }))
    }

    /// Entry `id` of `u` as a fresh blob (spec/keys.md §10), given every blob held of its commit: what this node may
    /// not encrypt afresh goes as the section it came in. None where it may not be made now.
    pub fn seal_body(&mut self, u: &Unit, id: &BodyId, held: &[HeldBlob], rng: &mut dyn NodeRng) -> Result<Option<Made>> {
        let Some(mut e) = self.unit_body(u, id)? else { return Ok(None) };
        let Some(m) = self.core.ix.commits.get(&id.commit).cloned() else { return Ok(None) };
        // what a strip leaves of it
        e.parts.retain(|ai| !strips(&m, *ai));
        if e.form != Form::Shared || id.header {
            return self.seal_entry(u, &e, &[], rng);
        }
        let want: PartSet = e.parts.iter().copied().filter(|ai| !matches!(m.hold(*ai), Some(Hold::Body))).collect();
        let (sections, parts) = self.held_sections(id, held, &want)?;
        self.seal_with(u, &e, &sections, parts, rng)
    }

    /// The sections of the shared blobs of `id` among `held`, those this node opened first, then the largest, none
    /// sharing a part with one taken; and the parts among `want` they open to. One it did not open goes only where
    /// every shared blob of the body it opened lists its parts: one a strip left out was left out by a node that
    /// opened it, so rewrites stripping different parts this node cannot open meet in one blob.
    fn held_sections(&mut self, id: &BodyId, held: &[HeldBlob], want: &PartSet) -> Result<(Vec<Section>, Vec<osis_commit::Part>)> {
        let c = &id.commit;
        let (mut all, mut opened, mut parts) = (Vec::new(), BTreeSet::new(), BTreeMap::new());
        for x in held {
            let b = osis_blob::blob_id(&x.bytes);
            let Some(row) = self.blob_of(&b).filter(|r| r.commit == *c && r.ends == id.ends && !r.copy) else { continue };
            let Some((key, _)) = self.unwrap_at(&x.unit, &b, &x.wrap) else { continue };
            let Ok(env) = osis_blob::open(&x.bytes, &key).and_then(|(_, pt)| Envelope::decode(&pt)) else { continue };
            for s in env.sections.into_iter().filter(|s| s.under.is_some()) {
                let d = s.digest();
                if !row.sealed.contains(&d) {
                    opened.insert(d);
                    if s.ais.iter().any(|ai| want.contains(ai)) {
                        let of = self.core.ix.commits.get(c).and_then(|m| Some((m.view.aspects.get(*s.ais.first()?)?.tid, env.header.is_split())));
                        let key = of.and_then(|(t, split)| Some((split, self.judged(|st| st.read_key(&t, &s.under?))?)));
                        if let Some((split, k)) = key && let Ok(Some((got, _))) = s.open(c, split, k.secret()) {
                            parts.extend(got.parts.into_iter().filter(|p| want.contains(&p.ai)).map(|p| (p.ai, p)));
                        }
                    }
                }
                all.push((d, s));
            }
        }
        let listed: Vec<PartSet> = self.core.ix.blob_parts.by().get(c).into_iter().flatten().filter_map(|b| self.core.ix.blob_parts.get(b)).filter(|x| x.ends == id.ends && !x.copy).map(|x| x.ais.clone()).collect();
        all.retain(|(d, s)| opened.contains(d) || listed.iter().all(|ais| s.ais.iter().all(|ai| ais.contains(ai))));
        all.sort_by_key(|(d, s)| (!opened.contains(d), std::cmp::Reverse(s.ais.len())));
        let mut seen = BTreeSet::new();
        all.retain(|(_, s)| s.ais.iter().all(|ai| !seen.contains(ai)) && {
            seen.extend(s.ais.iter().copied());
            true
        });
        Ok((all.into_iter().map(|x| x.1).collect(), parts.into_values().collect()))
    }

    /// Thing `t`'s held mintings with their orders (spec/history.md §11 Witness).
    pub fn mintings_of(&self, t: &Tid) -> Vec<crate::retention::Minting> {
        crate::retention::destroy::mintings(&self.core, t)
    }
}

