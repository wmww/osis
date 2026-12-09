//! The pend table (notes/verdicts-design.md, stratum 2): one verdict per stored copy (a pending
//! commit, or the parts of a held one waiting under its ID), saying what holds it back now. Its
//! inputs are what the verdict read (`Judge`), the time through the memo clock among them, so
//! whatever moves one judges the copy again and nothing is listed by hand. The act is an
//! examination (`examine`), run where the verdict differs from what the copy's last examination
//! found (`Indexes::pend_found`), which the examination records as it leaves the copy pending.

use super::Reason;
use crate::engine::judge::Judge;
use crate::engine::{Hold, Tx};
use osis_base::memo::Verdicts;
use osis_base::{CommitId, CreationRecord, Tid};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// The table's place in the fixed order (`memo::Verdicts`).
pub(crate) const STRATUM: u8 = 2;

/// The pend table (`Core::pend`).
pub(crate) type Table = Verdicts<CommitId, Stands>;

/// A new table, its subjects the pending set's keys.
pub(crate) fn table(pending: &crate::engine::maps::JMap<CommitId, Reason>) -> Table {
    Verdicts::new("pend", STRATUM, pending.feed(), pending.removals())
}

/// What a stored copy stands on (the pend verdict).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stands {
    /// Examined at the next open alone: set aside for a fault (`Reason::Fault`), or a copy this
    /// build does not read.
    Open,
    /// Not examined since the open loaded it.
    Unexamined,
    /// Its header's waits (`head`), and each stored part's state by index; `expired`: its expiry
    /// passed, so its parts go.
    Waits { expired: bool, head: Vec<Reason>, parts: Vec<(usize, Part)> },
}

/// A stored part's state in its copy's verdict.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// A late copy brings nothing for it (its body held, or gone for good: `takes_late`), or its
    /// content is frozen in a kept copy.
    Skip,
    /// A held purge request takes it, or its snapshot may carry a gone write (`pending_drops`
    /// strips it), and what it waits for besides (its leftover joins once that ends).
    Gone(Option<Reason>),
    /// It waits for this.
    Waits(Reason),
    /// Nothing held holds it back: examined, it applies, or waits on its pages or this build.
    Ready,
}

/// What a pending copy awaits, from its last examination's verdict (`Indexes::awaits`): read by
/// what keeps things for it (`retention::needed`) and by the loose records.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Await {
    /// A record not held.
    Record(Tid),
    /// A thing entering the node closure.
    Enters(Tid),
}

/// What the last examination of a copy found (`Indexes::pend_found`): its verdict then, what
/// that verdict awaits, and the things its header writes on.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub stands: Stands,
    pub awaits: Vec<Await>,
    pub on: Vec<Tid>,
}

/// The pend verdict of `id` (the module doc).
pub(crate) fn judge(j: &mut Judge<'_, '_>, id: &CommitId) -> Stands {
    judged(j, id).0
}

/// `judge`, with the things the copy's header writes on.
fn judged(j: &mut Judge<'_, '_>, id: &CommitId) -> (Stands, Vec<Tid>) {
    match j.pending(id) {
        None => return (Stands::Open, Vec::new()),
        // what it writes on is needed while it pends, as any pending commit's (`retention::needed`)
        Some(Reason::Fault) => return (Stands::Open, j.stored(id).map(|(_, b)| b.header.aspects.iter().map(|a| a.tid).collect()).unwrap_or_default()),
        Some(Reason::Unexamined) => return (Stands::Unexamined, Vec::new()),
        Some(_) => {}
    }
    let Some((_, copy)) = j.stored(id) else { return (Stands::Open, Vec::new()) };
    judged_copy(j, id, copy)
}

/// `judged` of `copy`, a copy of `id` (stored or being examined).
fn judged_copy(j: &mut Judge<'_, '_>, id: &CommitId, mut copy: osis_commit::CommitBlob) -> (Stands, Vec<Tid>) {
    let meta = j.commit(id).cloned();
    let mut h = meta.as_ref().map(|m| (*m.header).clone()).unwrap_or_else(|| copy.header.clone());
    let on: Vec<Tid> = h.aspects.iter().map(|a| a.tid).collect();
    if h.expires.is_some_and(|t| j.reached(t)) {
        return (Stands::Waits { expired: true, head: Vec::new(), parts: Vec::new() }, on);
    }
    if !j.resolve(&mut h) {
        let r = match j.created(&h.author) {
            None => Reason::UnknownCreated(h.author),
            Some(_) => Reason::WaitBlobs,
        };
        return (Stands::Waits { expired: false, head: vec![r], parts: Vec::new() }, on);
    }
    let on: Vec<Tid> = h.aspects.iter().map(|a| a.tid).collect();
    copy.header = h.clone();
    copy.settle_paths();
    let carried = super::carried_records(&h, &copy, id);
    let held: BTreeMap<Tid, CreationRecord> = h.aspects.iter().map(|a| a.tid).chain([h.author, h.purge_author()]).filter_map(|t| j.created(&t).map(|r| (t, r))).collect();
    let record = |t: &Tid| held.get(t).cloned().or_else(|| carried.get(t).cloned());
    let carried_rec = |t: &Tid| carried.get(t).cloned();
    let mut head = Vec::new();
    if let Err(r) = super::header_wait(&h, &record) {
        head.push(r);
    }
    if j.drifts(h.ts) {
        head.push(Reason::Drift);
    }
    let mut parts = Vec::new();
    for p in &copy.parts {
        let Some(a) = h.aspects.get(p.ai) else { continue };
        let skip = match &meta {
            Some(m) => matches!(m.hold(p.ai), Some(Hold::Body { .. })) || m.body_gone(p.ai) && !j.takes_late(id, p.ai),
            None => false,
        };
        let state = if skip || j.frozen(a) {
            Part::Skip
        } else {
            let path = match &meta {
                Some(m) => j.stated(m, &a.tid),
                None => match copy.path(&a.tid) {
                    Some(osis_commit::ThingPath::Known(x)) => Some((x.to(&a.tid).to_vec(), x.direct)),
                    _ => None,
                },
            };
            let wait = match j.part_wait(&h, id, a, path.as_ref().map(|(x, d)| (x.as_slice(), *d)), &record, &carried_rec) {
                Some(r) => Some(r),
                None if j.grant_unreached(&h, id, p, &carried_rec) => Some(Reason::MissingChain(h.author)),
                None => None,
            };
            match (j.purged(&h, id, p.ai) || j.carries_gone(id, p, &h), wait) {
                (true, w) => Part::Gone(w),
                (false, Some(r)) => Part::Waits(r),
                (false, None) => Part::Ready,
            }
        };
        parts.push((p.ai, state));
    }
    (Stands::Waits { expired: false, head, parts }, on)
}

impl Stands {
    /// What it awaits (`Await`): the records not held its waits name, the things entering.
    fn awaits(&self, held: impl Fn(&Tid) -> bool) -> Vec<Await> {
        let Stands::Waits { head, parts, .. } = self else { return Vec::new() };
        let reasons = head.iter().chain(parts.iter().filter_map(|(_, p)| match p {
            Part::Waits(r) | Part::Gone(Some(r)) => Some(r),
            _ => None,
        }));
        let mut out: Vec<Await> = reasons
            .filter_map(|r| match r {
                Reason::MissingChain(t) | Reason::UnknownCreated(t) if !held(t) => Some(Await::Record(*t)),
                Reason::Outside(t) => Some(Await::Enters(*t)),
                _ => None,
            })
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// The records its waits name, held or not.
    pub(crate) fn records(&self) -> Vec<Tid> {
        let Stands::Waits { head, parts, .. } = self else { return Vec::new() };
        head.iter()
            .chain(parts.iter().filter_map(|(_, p)| match p {
                Part::Waits(r) | Part::Gone(Some(r)) => Some(r),
                _ => None,
            }))
            .filter_map(|r| match r {
                Reason::MissingChain(t) | Reason::UnknownCreated(t) => Some(*t),
                _ => None,
            })
            .collect()
    }
}

/// An examination of `id` begins on `copy` (`examine`): its verdict now, which what it leaves
/// stored is recorded as (`found`).
pub(crate) fn examining(tx: &mut Tx<'_>, id: &CommitId, copy: &osis_commit::CommitBlob) {
    let (stands, _) = osis_base::memo::unrecorded(|| judged_copy(&mut Judge::of(tx), id, copy.clone()));
    tx.core.pend_seen.insert(*id, stands);
}

/// Records what an examination leaving `id` pending (or no longer) found: its verdict now
/// (`Indexes::pend_found`), and what that awaits (`Indexes::awaits`). A record newly awaited is
/// learned if loose and judged at the pass's end; so is a thing newly awaited to enter, and one
/// no longer awaited is judged again (`retention::needed`). Called by every write of the pending
/// set (`waits::set_pending`), so the record follows it in every transaction and rollback.
pub(crate) fn found(tx: &mut Tx<'_>, id: &CommitId) {
    let seen = tx.core.pend_seen.remove(id);
    let now = match tx.core.ix.pending.get(id) {
        None | Some(Reason::Unexamined) => None,
        Some(r) => {
            let fault = *r == Reason::Fault;
            let (mut stands, on) = osis_base::memo::unrecorded(|| judged(&mut Judge::of(tx), id));
            // an examination decided on its verdict as it began: what it left stored is recorded
            // as judged then, so an input its own acts moved since (a part applying, a role
            // moving) differs from it and the copy is examined again
            if let (Some(Stands::Waits { expired, head, parts }), Stands::Waits { parts: stored, .. }, false) = (seen, &stands, fault) {
                let kept: BTreeSet<usize> = stored.iter().map(|(ai, _)| *ai).collect();
                stands = Stands::Waits { expired, head, parts: parts.into_iter().filter(|(ai, _)| kept.contains(ai)).collect() };
            }
            let awaits = stands.awaits(|t| tx.core.created(t).is_some());
            Some(Found { stands, awaits, on })
        }
    };
    let old = tx.core.ix.pend_found.get(id).cloned();
    if old.as_deref() == now.as_ref() {
        return;
    }
    let was: BTreeSet<Await> = old.iter().flat_map(|f| f.awaits.iter().copied()).collect();
    let is: BTreeSet<Await> = now.iter().flat_map(|f| f.awaits.iter().copied()).collect();
    for w in was.difference(&is) {
        tx.core.ix.awaits.remove(w, id);
        // held for itself while awaited (`retention::needed::Root::Awaited`): judged again
        if let Await::Enters(t) = w {
            tx.core.note_lost(*t);
        }
    }
    for w in is.difference(&was) {
        tx.core.ix.awaits.insert(*w, *id);
        match w {
            Await::Record(t) => {
                tx.core.waits.loose.want(t);
                // judged once the pass ends: a record nothing needs is not awaited (`retention::needed`)
                tx.core.note_pass_due(*t);
            }
            // judged once the pass ends: what no synced unit carries goes (`needed::uncarried`)
            Await::Enters(t) => tx.core.note_pass_due(*t),
        }
    }
    match now {
        Some(f) => drop(tx.core.ix.pend_found.insert(*id, Arc::new(f))),
        None => drop(tx.core.ix.pend_found.remove(id)),
    }
}

/// The stored copies to examine: those whose verdict, judged again where what it read moved,
/// differs from what their last examination found (`memo::Verdicts::due`). A copy given and not
/// examined (a unit taken alone, a rollback) is given again until it agrees.
pub(crate) fn due(tx: &mut Tx<'_>) -> BTreeSet<CommitId> {
    let Some(mut t) = tx.core.pend.take() else { return BTreeSet::new() };
    let ids = t.due(
        tx,
        |tx, k| tx.core.ix.pending.contains_key(k),
        |tx, k| judge(&mut Judge::of(tx), k),
        |tx, k, v| tx.core.ix.pend_found.get(k).is_some_and(|f| f.stands == *v),
    );
    tx.core.pend = Some(t);
    ids.into_iter().collect()
}

/// Whether `id`'s pend verdict now is what its last examination found: a copy of it bringing
/// nothing new is a lookup only then (`apply::rearrival`).
pub(crate) fn agrees(tx: &mut Tx<'_>, id: &CommitId) -> bool {
    let now = osis_base::memo::unrecorded(|| judge(&mut Judge::of(tx), id));
    tx.core.ix.pend_found.get(id).is_some_and(|f| f.stands == now)
}

/// Whether something here awaits record or entry `w` (`Indexes::awaits`).
pub(crate) fn awaited(core: &crate::engine::Core, w: &Await) -> bool {
    core.ix.awaits.contains_key(w)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use crate::engine::{DropFor, Dropped, Hold};
    use crate::local_peer::LocalPeer;
    use crate::Mutation;
    use osis_base::{Ak, CommitId, Time, Value};
    use osis_schema::core_types as ct;
    use std::collections::BTreeMap;

    const T0: Time = Time(1_700_000_000_000);
    const HOUR: u64 = 3_600_000;

    /// A node's thing keeping the signal `t:log~0` an hour from each fire's `ts`, and a commit
    /// firing it: the node, the commit and the fire's part.
    fn fired() -> (LocalPeer, CommitId, usize) {
        let mut lp = LocalPeer::fresh(1, T0);
        let a = lp.peers[0].engine.tid();
        let (t, _) = lp.peers[0].engine.create_with_admin(&a).unwrap();
        let log = Ak::new("t:log~0").unwrap();
        let keep = ct::RetentionEntry { history: Some(osis_schema::History::Keep { until: None, after: Some(HOUR) }), ..Default::default() };
        let mut m = Mutation::new();
        m.set(t, &ct::RETENTION, &ct::RetentionSetting::from(BTreeMap::from([(log.clone(), keep)]))).unwrap();
        lp.peers[0].commit(m).unwrap();
        lp.hold(t);
        let mut m = Mutation::new();
        m.set(t, &log, &Value::Int(1)).unwrap();
        let c = lp.peers[0].commit(m).unwrap().unwrap();
        let ai = lp.peers[0].engine.core.ix.commits.get(&c).unwrap().view.aspect(&t, "t:log~0").unwrap();
        (lp, c, ai)
    }

    /// Part `ai` of held `c` dropped for `why`, and a late copy of it stored pending under `c`,
    /// waiting on what nothing here brings: what takes it out is its verdict moving alone.
    fn late_copy(lp: &mut LocalPeer, c: &CommitId, ai: usize, why: DropFor) {
        let blob = lp.peers[0].engine.package_with_record(c).unwrap().unwrap().1;
        let mut copy = (*blob).clone();
        copy.parts.retain(|p| p.ai == ai);
        let e = &mut lp.peers[0].engine;
        e.run(|tx| {
            let mut m = tx.core.ix.commits.get(c).cloned().unwrap();
            m.set_hold(ai, Hold::Dropped(Dropped { why, ..Dropped::default() }));
            tx.put_meta_record(c, m)?;
            assert!(crate::retention::takes_late(tx.core, c, ai), "a copy of it joins");
            super::super::pend(tx, c, osis_store::PendingKind::Pending, None, &copy.encode(), super::Reason::WaitBlobs, Some(&copy.header))
        })
        .unwrap();
        assert!(e.pends(c), "the copy waits");
    }

    // spec/history.md §7 Signals (a fire past its keep bound takes no copy), spec/commits.md §4
    // Judged again: a stored late copy of a dropped fire goes once the fire passes its keep
    // bound, by the clock alone: its verdict read the time up to the bound, and the clock's wake
    // then judges it again (order seed 294126764479's lost commit, notes/verdicts-design.md Faces).
    #[test]
    fn a_late_copy_of_a_fire_goes_at_its_keep_bound() {
        let (mut lp, c, ai) = fired();
        late_copy(&mut lp, &c, ai, DropFor::Other);
        let e = &mut lp.peers[0].engine;
        let ts = e.core.ix.commits.get(&c).unwrap().view.ts.wall_ms().0;
        assert_eq!(e.next_timer().unwrap(), Some(ts + HOUR), "a wake at the keep bound");
        lp.advance(HOUR - 1_000);
        lp.peers[0].tick().unwrap();
        assert!(lp.peers[0].engine.pends(&c), "before the bound it stays");
        lp.advance(1_000);
        assert!(lp.peers[0].engine.timers_due());
        lp.peers[0].tick().unwrap();
        assert!(!lp.peers[0].engine.pends(&c), "past the bound no copy is taken: it goes");
    }

    // spec/history.md §11 Destruction, §10 Invalid, spec/commits.md §4 Judged again: a late copy of
    // a part dropped with its destroyed thing joins, one of a part dropped as invalid never does:
    // the part re-marked invalid takes its stored copy out, in the transaction that re-marks it
    // (its verdict reads the part's hold, notes/verdicts-design.md Faces).
    #[test]
    fn a_late_copy_goes_when_its_part_is_re_marked_invalid() {
        let (mut lp, c, ai) = fired();
        late_copy(&mut lp, &c, ai, DropFor::Destroyed);
        let e = &mut lp.peers[0].engine;
        e.run(|tx| crate::retention::drop_again(tx, &c, ai, DropFor::Invalid)).unwrap();
        assert!(!e.pends(&c), "a copy of an invalid part never joins: it goes");
    }
}
