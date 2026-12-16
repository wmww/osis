//! Memory-class retention: superseded memory parts vanish whole (spec/sync-compaction.md §2 superseded
//! parts); an expired one is held as its
//! leftover like a durable one (spec/crdt.md §4.7) and drops once covered (`drop_covered`). A
//! memory commit no part of which is held any more is forgotten, header included
//! (`apply::unindex_commit`, spec/history.md §12 Forgetting); a held part falling asks peers
//! for what it may have superseded (`fell`). Invariant: a memory
//! aspect's state is the join of the valid parts held of it, so two nodes holding the same
//! memory commits read alike whatever was superseded when.

use crate::engine::maps::{JMap, JSetMap};
use crate::engine::{Engine, Meta, Tx};
use crate::error::Result;
use osis_base::{Ak, CommitId, Tid, Ts};
use osis_commit::EphClass;
use osis_crdt::Fragment;
use std::collections::BTreeSet;

/// Delta `ai` of memory commit `c` vanishes whole: its body drops and the aspect is rebuilt
/// without its writes (resets and removals included), as at a node that never held it. The
/// aspect, when anything went.
pub(crate) fn vanish(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Option<(Tid, Ak)>> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(None) };
    let Some(a) = m.header.aspects.get(ai) else { return Ok(None) };
    if m.is_dropped(ai) {
        return Ok(None);
    }
    let (tid, ak) = (a.tid, a.ak.clone());
    super::drop_part(tx, c, ai)?;
    crate::apply::rebuild(tx, &tid, &ak)?;
    Ok(Some((tid, ak)))
}

/// A held part on memory aspect `(tid, ak)` falls here (turns invalid, `apply::validity`, or is
/// purged, `drop_body`), so a part it superseded may read again (spec/sync-compaction.md §2 Superseded
/// parts; a snapshot's covered bodies likewise, §1 A snapshot turning invalid). Each part dropped
/// as superseded on the aspect whose commit is still known is fetched again (its mark cleared,
/// `drops` reopens it), and node-sync asks its peers for their live ephemeral entries of the
/// units holding `tid` (`Core::fell`), so one forgotten comes back from any holder. Each is
/// judged again on arrival: one a standing part supersedes drops again. Invariant: a node holds
/// no part as superseded that no valid held part supersedes, beyond the time to fetch it again;
/// the trigger is a held part's validity or purge, each judged alike from the held set.
pub(crate) fn fell(tx: &mut Tx<'_>, tid: &Tid, ak: &Ak) {
    let k = (*tid, ak.clone());
    let cs: Vec<CommitId> = tx.core.ix.by_aspect.get(&k).into_iter().flatten().map(|x| x.1).collect();
    for c in cs {
        let Some(mut m) = tx.core.ix.commits.get(&c).cloned() else { continue };
        let Some(ai) = m.aspect(tid, ak).filter(|ai| super::drops::superseded(&m, *ai)) else { continue };
        if let Some(d) = m.dropped_mut(ai) {
            d.superseded = false;
        }
        tx.core.put_meta(c, m);
    }
    tx.core.fell.insert(*tid);
    tx.core.fell.remove(tid);
}

/// Forgets memory commit `c` once no part of it is held (each dropped or never received) and
/// none waits: as if it had never applied (`unindex_commit`), its receipt kept. A copy arriving
/// again applies again and goes again by the same rule. One with a part dropped while invalid
/// stays known (`super::kept_invalid`): a copy is not taken while it stays invalid, and valid again it
/// is fetched (`drops`), the commit known until the part is back (`Missing::ToFetch`: a
/// part to come is not spent); node-sync forgets it once it knows no entry of it
/// (`Engine::forgettable`, spec/sync-compaction.md §2 forgetting). One with a part dropped as
/// superseded goes at once, as a covered one: should its superseder fall, peers are asked
/// again (`fell`).
pub(crate) fn forget_if_spent(tx: &mut Tx<'_>, c: &CommitId) -> Result<()> {
    let Some(m) = tx.core.ix.commits.get(c) else { return Ok(()) };
    if !m.view.memory || m.dropped_parts().next().is_none() || (0..m.view.aspects.len()).any(|ai| m.holds(ai)) || tx.core.ix.pending.contains_key(c) || super::kept_invalid(m) {
        return Ok(());
    }
    crate::apply::unindex_commit(tx, c)
}


/// spec/sync-compaction.md §2 (superseded parts): on `aspects`, each held part of a plain memory commit a
/// valid held part of another commit of its author supersedes (`supersedes`) vanishes whole. Run when parts of a memory aspect turn valid (each commit judged
/// against every other: a cost per flip quadratic in the commits held on the aspect). The aspects
/// changed.
pub(crate) fn drop_superseded(tx: &mut Tx<'_>, aspects: &BTreeSet<(Tid, Ak)>) -> Result<BTreeSet<(Tid, Ak)>> {
    let mut cands: BTreeSet<CommitId> = BTreeSet::new();
    for k in aspects {
        for (_, c) in tx.core.ix.by_aspect.get(k).into_iter().flatten() {
            if tx.core.ix.commits.get(c).is_some_and(plain_memory) {
                cands.insert(*c);
            }
        }
    }
    drop_superseded_of(tx, cands, None)
}

/// `drop_superseded` on memory commit `id` applied: `id` itself, and the held commits of its
/// author a part of `id` supersedes, are judged. A function of the commits held, so convergent:
/// before `id` came no held commit was superseded, so only one `id` supersedes a part of can be
/// now. Cost: `id`'s parts decoded once, and the author's held expiring parts filed at one of
/// their places (`Supersedable`) decoded once each: what the author holds at those
/// places alone. Those spent are forgotten (`forget_if_spent`), but `id` (its caller forgets it
/// once done). The aspects changed.
pub(crate) fn drop_superseded_by(tx: &mut Tx<'_>, id: &CommitId) -> Result<BTreeSet<(Tid, Ak)>> {
    let Some(m) = tx.core.ix.commits.get(id).filter(|m| plain_memory(m)).cloned() else { return Ok(BTreeSet::new()) };
    let mut cands: BTreeSet<CommitId> = [*id].into();
    let Some(q_exp) = m.header.expires else { return drop_superseded_of(tx, cands, Some(id)) };
    for (ai, a) in m.header.aspects.iter().enumerate() {
        if !m.holds(ai) {
            continue;
        }
        let q = joined(tx, id, ai)?;
        let places = index_part(tx, id, ai, &q);
        if !m.valid_at(ai) {
            continue;
        }
        for place in places {
            let key = (a.tid, a.ak.clone(), m.view.author, place);
            let found: Vec<(CommitId, usize, Option<u64>)> = tx
                .core
                .ix
                .supersedable
                .parts
                .of(&key)
                .into_iter()
                .filter(|(ts, x)| *ts < m.view.ts && *x != *id && !cands.contains(x))
                .filter_map(|&(_, x)| {
                    let xm = tx.core.ix.commits.get(&x).filter(|xm| plain_memory(xm) && xm.view.author == m.view.author && xm.header.expires.is_some_and(|t| t <= q_exp))?;
                    let xai = xm.aspect(&a.tid, &a.ak).filter(|xai| xm.holds(*xai))?;
                    Some((x, xai, xm.header.expires))
                })
                .collect();
            for (x, xai, x_exp) in found {
                if supersedes(&q, Some(q_exp), &joined(tx, &x, xai)?, x_exp) {
                    cands.insert(x);
                }
            }
        }
    }
    drop_superseded_of(tx, cands, Some(id))
}

/// A part's aspect, author and least place (`Supersedable`).
type Place = (Tid, Ak, Tid, Vec<osis_crdt::At>);

crate::engine::group::indexes! {
/// The held parts of plain memory commits that expire, where a later part finds those it
/// supersedes.
pub struct Supersedable {
    /// Per (thing, aspect, author, place) the held parts of plain memory commits that expire, each
    /// under its least place (`osis_crdt::Fragment::places`): a later part of the author
    /// supersedes only a part writing at none of the places it does not, so its own places find
    /// every part it may supersede (`drop_superseded_by`). Set where the part
    /// is judged (`index_part`), gone with the part (`follow`).
    parts: JSetMap<Place, (Ts, CommitId)> = apart,
    /// `parts`' key per part.
    at: JMap<(CommitId, usize), Place> = apart,
}
}

impl Supersedable {
    /// Drops each part of `id` not held (every part unless `held`).
    pub(crate) fn follow(&mut self, id: &CommitId, m: &Meta, held: bool) {
        if !m.view.memory {
            return;
        }
        for ai in (0..m.parts()).filter(|ai| !held || !m.holds(*ai)) {
            if let Some(k) = self.at.remove(&(*id, ai)) {
                self.parts.remove(&k, &(m.view.ts, *id));
            }
        }
    }
}

/// Files held part `ai` of plain memory commit `c`, of fragment `f`, under its least place in
/// `Supersedable` (moved there if filed elsewhere), when it expires: a part that does
/// not is never superseded. `f`'s places.
fn index_part(tx: &mut Tx<'_>, c: &CommitId, ai: usize, f: &Fragment) -> BTreeSet<Vec<osis_crdt::At>> {
    let places = f.places();
    let Some(m) = tx.core.ix.commits.get(c) else { return places };
    let (Some(a), true) = (m.header.aspects.get(ai), m.header.expires.is_some()) else { return places };
    let e = (m.view.ts, *c);
    let key = places.first().map(|p| (a.tid, a.ak.clone(), m.view.author, p.clone()));
    if let Some(old) = tx.core.ix.supersedable.at.get(&(*c, ai)).cloned()
        && Some(&old) != key.as_ref()
    {
        tx.core.ix.supersedable.parts.remove(&old, &e);
        tx.core.ix.supersedable.at.remove(&(*c, ai));
    }
    if let Some(k) = key {
        tx.core.ix.supersedable.parts.insert(k.clone(), e);
        tx.core.ix.supersedable.at.insert((*c, ai), k);
    }
    places
}

/// Of `cands`, each held part superseded (`superseder`) vanishes whole, marked so
/// (`Dropped::superseded`: its drop stands until a held part on its aspect falls, `fell`), and
/// a commit so spent is forgotten (`forget_if_spent`), but `keep`. The aspects changed.
fn drop_superseded_of(tx: &mut Tx<'_>, cands: BTreeSet<CommitId>, keep: Option<&CommitId>) -> Result<BTreeSet<(Tid, Ak)>> {
    let mut changed = BTreeSet::new();
    for c in cands {
        let n = tx.core.ix.commits.get(&c).map_or(0, |m| m.view.aspects.len());
        for ai in 0..n {
            if !tx.core.ix.commits.get(&c).is_some_and(|m| m.holds(ai)) {
                continue;
            }
            if !superseder(tx, &c, ai)? {
                continue;
            }
            changed.extend(vanish(tx, &c, ai)?);
            if let Some(mut m) = tx.core.ix.commits.get(&c).cloned()
                && let Some(d) = m.dropped_mut(ai)
            {
                d.superseded = true;
                tx.core.put_meta(c, m);
            }
        }
        if keep != Some(&c) {
            forget_if_spent(tx, &c)?;
        }
    }
    Ok(changed)
}

/// spec/sync-compaction.md §2 (compaction, memory class): on `aspects`, each held memory body a valid held
/// memory snapshot covers (`covered`, spec/history.md §5) is dropped as covered at once, its keep
/// bounds aside (memory class keeps none), and its commit forgotten once spent (`keep` aside: the
/// commit being applied, its caller forgets it). Of covered-equal snapshots (equal `ts`) the higher commit ID
/// goes, as on the durable path. A function of the commits held, so holders of the same ones
/// keep the same bodies. Run when parts of a memory aspect turn valid, and for `new` alone when it
/// applies or goes (a body judged against the held snapshots; a snapshot, every held
/// body against it and it against the others): whether one body is covered by one snapshot
/// depends on those two alone. The commits dropped from.
///
/// An author keeps its own bodies until one of its own snapshots covers them (notes/ephemeral.md
/// What follows from memory): a cover drops live bodies, and a snapshot its compactor's lowering
/// does not list falls (spec/validity.md §2.6), so what it covered would be gone at every
/// holder; each author then still holds its own writes and logs them again once the fall is
/// seen.
pub(crate) fn drop_covered(tx: &mut Tx<'_>, aspects: &BTreeSet<(Tid, Ak)>, keep: Option<&CommitId>, new: Option<&CommitId>) -> Result<BTreeSet<CommitId>> {
    let mut dropped = BTreeSet::new();
    let me = tx.core.tid();
    let held_on = |tx: &Tx<'_>, c: &CommitId, tid: &Tid, ak: &Ak| -> Option<(usize, bool, Tid)> {
        let m = tx.core.ix.commits.get(c).filter(|m| m.view.memory)?;
        let ai = m.aspect(tid, ak).filter(|ai| m.holds(*ai))?;
        Some((ai, m.view.kind.is_compaction(), m.view.author))
    };
    for (tid, ak) in aspects {
        let snaps: Vec<(CommitId, Tid)> = tx
            .core
            .held_snapshots(&(*tid, ak.clone()))
            .filter_map(|x| {
                let (_, snap, author) = held_on(tx, &x.1, tid, ak)?;
                (snap && crate::apply::copies::snapshot_valid(tx.core, &x.1, tid, ak)).then_some((x.1, author))
            })
            .collect();
        if snaps.is_empty() {
            continue;
        }
        // a new body: judged alone against the snapshots; a new snapshot: every body against
        // it, it against the rest; else every body against every snapshot
        let new_snap = new.filter(|n| snaps.iter().any(|x| x.0 == **n));
        let bodies: Vec<CommitId> = match new {
            Some(n) if new_snap.is_none() => vec![*n],
            _ => tx.core.ix.by_aspect.get(&(*tid, ak.clone())).into_iter().flatten().map(|x| x.1).collect(),
        };
        let holds = |tx: &Tx<'_>, c: &CommitId| tx.core.ix.commits.get(c).is_some_and(|m| m.aspect(tid, ak).is_some_and(|ai| m.holds(ai)));
        // the aspect rebuilt once for all the drops (a covered body's writes are in its coverer:
        // the state a drop reads is unchanged by the others)
        let r = crate::apply::run_batched(tx, |tx| {
            for c in bodies {
                let Some((ai, _, author)) = held_on(tx, &c, tid, ak) else { continue };
                for (s, snap_author) in &snaps {
                    if new_snap.is_some_and(|n| *n != c && *n != *s) {
                        continue;
                    }
                    if *s == c || !holds(tx, s) || !holds(tx, &c) || (author == me && *snap_author != me) || super::others_own_cover(tx.core, s) {
                        continue;
                    }
                    if !super::snapshot::drops_under(tx, s, &c, tid, ak)? {
                        continue;
                    }
                    // accessible history stays to its keep bound (spec/history.md §4), a waiting part
                    // to its wait's end (`bounds::cover_due`)
                    let keep = super::bounds::part_keep(tx, &c, tid, ak)?;
                    if !tx.core.ix.commits.get(&c).is_some_and(|m| super::bounds::cover_due(tx.core, &c, m, ai, keep)) {
                        break;
                    }
                    // a bare leftover not past its expiry (purged) stays (`drop_part_for`)
                    super::drop_part_for(tx, &c, ai, super::DropFor::Cover)?;
                    if !holds(tx, &c) {
                        dropped.insert(c);
                    }
                    break;
                }
            }
            Ok(())
        });
        r?;
    }
    for c in &dropped {
        if keep != Some(c) {
            forget_if_spent(tx, c)?;
        }
    }
    Ok(dropped)
}

/// After a part of memory commit `c` went at its expiry: `c` alone is judged again
/// (spec/sync-compaction.md §2: its leftover may be superseded now). Not forgotten here: its caller
/// does.
pub(crate) fn superseded_rest(tx: &mut Tx<'_>, c: &CommitId) -> Result<BTreeSet<(Tid, Ak)>> {
    let Some(n) = tx.core.ix.commits.get(c).filter(|m| plain_memory(m)).map(|m| m.parts()) else { return Ok(BTreeSet::new()) };
    // a leftover writes at fewer places: filed again under its least
    for ai in 0..n {
        if tx.core.ix.commits.get(c).is_some_and(|m| m.holds(ai)) {
            let f = joined(tx, c, ai)?;
            index_part(tx, c, ai, &f);
        }
    }
    drop_superseded_of(tx, [*c].into(), Some(c))
}

/// A held plain memory commit (what the superseded rule judges).
pub(crate) fn plain_memory(m: &crate::engine::Meta) -> bool {
    m.view.memory && m.header.ephemeral == Some(EphClass::Plain)
}

/// Whether held part `ai` of plain memory commit `c` expires, keeps no history (a keep bound
/// only limits drops, spec/history.md §4), carries no reset and is superseded by a valid held part
/// of another plain memory commit of its author on the aspect (`supersedes`).
/// Judged by the two parts alone, whatever else either commit holds.
fn superseder(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<bool> {
    let Some(m) = tx.core.ix.commits.get(c).filter(|m| plain_memory(m)).cloned() else { return Ok(false) };
    let (Some(p_exp), Some(a)) = (m.header.expires, m.header.aspects.get(ai)) else { return Ok(false) };
    if super::history::of(tx.core, &a.tid, &a.ak).keeps() {
        return Ok(false);
    }
    let p = joined(tx, c, ai)?;
    if p.has_any_reset() {
        return Ok(false);
    }
    // newest first, one at a time, down to `c`'s own `ts`: a superseder is stamped later
    let k = (a.tid, a.ak.clone());
    let mut next: Option<(osis_base::Ts, CommitId)> = None;
    loop {
        let step = {
            let Some(set) = tx.core.ix.by_aspect.get(&k) else { break };
            match &next {
                None => set.iter().next_back().copied(),
                Some(x) => set.range(..*x).next_back().copied(),
            }
        };
        let Some(x) = step.filter(|x| x.0 > m.view.ts) else { break };
        next = Some(x);
        let x = x.1;
        let Some((xai, x_exp)) = tx.core.ix.commits.get(&x).filter(|xm| x != *c && plain_memory(xm) && xm.view.author == m.view.author && xm.header.expires.is_some_and(|t| t >= p_exp)).and_then(|xm| {
            let xai = xm.aspect(&a.tid, &a.ak).filter(|xai| xm.holds(*xai) && xm.valid_at(*xai))?;
            Some((xai, xm.header.expires))
        }) else {
            continue;
        };
        if supersedes(&joined(tx, &x, xai)?, x_exp, &p, Some(p_exp)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Held part `ai` of `c` as one fragment.
pub(crate) fn joined(tx: &mut Tx<'_>, c: &CommitId, ai: usize) -> Result<Fragment> {
    let mut f = Fragment::default();
    if let Some(x) = crate::apply::held_fragment(tx, c, ai)? {
        f.join(x);
    }
    Ok(f)
}

/// Whether writes `q` of an author supersede its earlier writes `p` on one aspect (spec/sync-compaction.md
/// §2 Superseded parts): `p` expires (`p_exp`), `q` too and no earlier (`q_exp`), every write of
/// `q` is later than every write of `p`, and the fragments' share holds (`Fragment::supersedes`).
/// While `q` is held nothing reads `p`, and `p` goes first.
pub(crate) fn supersedes(q: &Fragment, q_exp: Option<u64>, p: &Fragment, p_exp: Option<u64>) -> bool {
    osis_base::costs::count("supersede: parts judged", 1);
    let Some(tp) = p_exp else { return false };
    // a superseder expires, no earlier than `p`: a plain one could be absorbed by a cover that
    // does not supersede `p`, and a node getting only the cover would hold `p`
    if q_exp.is_none_or(|t| t < tp) {
        return false;
    }
    let Some(newest_p) = p.writes().into_iter().filter_map(|(_, ts)| ts).max() else { return false };
    let qw = q.writes();
    !qw.is_empty() && qw.iter().all(|(_, ts)| ts.is_some_and(|t| t > newest_p)) && q.supersedes(p)
}

impl Engine {
    /// `Supersedable` is what the parts held give (`Engine::check_index`).
    pub(crate) fn checked_supersedable(&mut self) -> Result<()> {
        // each filed part is held, under the key it is filed by (`retention::memory::index_part`)
        for ((c, ai), k) in self.core.ix.supersedable.at.iter() {
            let m = self.core.ix.commits.get(c);
            assert!(m.is_some_and(|m| m.holds(*ai) && self.core.ix.supersedable.parts.contains(k, &(m.view.ts, *c))), "supersedable: {c:?} part {ai} filed but not held");
        }
        assert_eq!(self.core.ix.supersedable.parts.entries().len(), self.core.ix.supersedable.at.iter().count(), "supersedable: one key per filed part");
        // and each held part of a plain memory commit that expires is filed, under its least
        // place: one left out is never superseded here, though it is at a holder that filed it
        let parts: Vec<(CommitId, usize)> = self.core.ix.commits.iter().filter(|(_, m)| plain_memory(m) && m.header.expires.is_some()).flat_map(|(c, m)| (0..m.parts()).filter(|ai| m.holds(*ai)).map(move |ai| (*c, ai))).collect();
        for (c, ai) in parts {
            let least = self.read(|tx| joined(tx, &c, ai))?.places().into_iter().next();
            assert_eq!(self.core.ix.supersedable.at.get(&(c, ai)).map(|k| &k.3), least.as_ref(), "supersedable: {c:?} part {ai} filed under its least place");
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use osis_base::{Tid, Ts, Value, ValueMap};
    use osis_crdt::{AnyView, DeltaBuilder, Fragment, Op, PathOp, PathSeg, Session, Source, Writer};

    fn src(n: u8) -> Source {
        Source::session(Session { node: Tid::from_bytes([n; 15]), nonce: [0; osis_crdt::SESSION_NONCE_LEN] })
    }

    /// `n`'s delta of `op` at `path` over `st`, stamped `ts`.
    fn delta(st: &Fragment, n: u8, ts: u64, path: &[&str], op: Op) -> Fragment {
        let mut b = DeltaBuilder::new(st, Writer::new(Ts::from_u64(ts).unwrap(), src(n), ts));
        let path = path.iter().map(|k| PathSeg::Key(Value::Str((*k).into()))).collect();
        b.apply(&PathOp { path, op }, &AnyView).unwrap();
        b.finish().unwrap().0
    }

    // spec/sync-compaction.md §2 Superseded parts: node 1 creates record `k`; node 2 writes
    // `k.a` into it (`p`), then later `k.b` or `m` (`q`); or `k.z` twice. Without the creation `k`
    // reads as nothing, so read equality cannot tell whether dropping `p` loses `k.a` wherever
    // the creation is held: a write into a record the part does not create must be dead under
    // `q`, as the first `k.z` is under the second.
    #[test]
    fn a_write_into_anothers_record_goes_only_once_dead() {
        let inner = |k: &str| Value::Map(ValueMap::from_iter([(Value::Str(k.into()), Value::Int(1))]));
        let st = delta(&Fragment::default(), 1, 1, &["k"], Op::Set(inner("z")));
        let p = delta(&st, 2, 10, &["k", "a"], Op::Set(Value::Int(1)));
        for q in [delta(&st, 2, 20, &["k", "b"], Op::Set(Value::Int(2))), delta(&st, 2, 20, &["m"], Op::Set(Value::Int(2)))] {
            assert!(!super::supersedes(&q, Some(100), &p, Some(50)), "{q:?}");
        }
        let z = delta(&st, 2, 10, &["k", "z"], Op::Set(Value::Int(5)));
        assert!(super::supersedes(&delta(&st, 2, 20, &["k", "z"], Op::Set(Value::Int(2))), Some(100), &z, Some(50)), "k.z written again");
        assert!(p.holds_uncreated() && p.read() == Some(Value::Map(ValueMap::new())), "k hidden in p alone");
    }

    // spec/sync-compaction.md §2 Superseded parts: a fresh `Put` of `k` makes an entry of its own,
    // and the next one reads over it, yet it is no superseder: dropped, the first entry would take
    // with it what others write into it, and a removal of `k` written where it was dropped would
    // leave it live (crdt-model `superseded_parts_change_no_read`, `Supersede::Records`).
    #[test]
    fn a_part_making_a_record_is_never_superseded() {
        let none = Fragment::default();
        let p = delta(&none, 2, 10, &["k"], Op::Put(Value::Int(1)));
        let q = delta(&none, 2, 20, &["k"], Op::Put(Value::Int(2)));
        let mut j = q.clone();
        j.join(p.clone());
        assert_eq!(j.read(), q.read(), "the later entry reads over the first");
        assert!(!super::supersedes(&q, Some(100), &p, Some(50)));
    }
}
