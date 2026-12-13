//! Receipts (spec/validity.md §1.7 Frontier, notes/removal.md): what a lowering's
//! frontier lists, by commit ID only. A held commit counts as received at its meta's receipt
//! time. Pending and parked commits are not received; snapshot frontiers and `Absorbed` are no
//! receipts (spec/crdt.md §8).

use crate::engine::{Core, Engine};
use crate::error::Result;
use osis_base::{Ak, CommitId, Holder, Tid, Time};
use osis_schema::core_types::{Frontier, is_role_class};
use std::collections::{BTreeMap, BTreeSet};

impl Engine {
    /// The frontier a lowering stamped now must embed (spec/validity.md §1.7 Frontier), by commit ID:
    /// per aspect the scope puts in question and per lowered node, that node's commits this
    /// node received by `as_of` (at their meta's receipt time; bodies held, dropped or compacted
    /// alike; memory commits as durable ones, a forgotten one not received); and, where it falls
    /// below write, its held commits acting for that thing; and every purge request whose right
    /// may rest on a role it puts in question (`retention::requests_resting_on`). This node's own receipts only. A lowering stamps it as
    /// of now; an earlier `as_of` gives the frontier as of then.
    pub fn frontier(&mut self, scope: &LoweringScope, as_of: Time) -> Result<Frontier> {
        Ok(self.frontier_and_requests(scope, as_of)?.0)
    }

    /// `frontier_and_requests` fitted to the list bound (`fit`): what is left out of content the
    /// lowerer's own addenda list instead.
    pub(crate) fn frontier_fitted(&mut self, scope: &LoweringScope, as_of: Time, keep: &BTreeSet<CommitId>) -> Result<Frontier> {
        let (mut f, content, requests) = self.frontier_and_requests(scope, as_of)?;
        f.commits.extend(keep.iter().copied());
        let out: Vec<CommitId> = content.into_iter().chain(requests).filter(|c| !keep.contains(c)).collect();
        fit(&mut f, &out, self.core.list_bound);
        Ok(f)
    }

    /// The (lowered node, thing, aspect) triples `scope` puts in question (spec/validity.md
    /// §1.4): role-class and admin-only (`^`) aspects for a fall below admin, every aspect for a
    /// fall below write.
    fn scope_aspects(&self, scope: &LoweringScope) -> Vec<(Tid, Tid, Ak)> {
        let admin_class = |ak: &Ak| is_role_class(ak.as_str()) || ak.admin_only();
        let mut aspects: Vec<(Tid, Tid, Ak)> = Vec::new();
        for (node, things) in &scope.roles {
            for ((t, ak), _) in things.iter().flat_map(|t| self.core.aspects_of(t)).filter(|((_, ak), _)| admin_class(ak)) {
                aspects.push((*node, *t, ak.clone()));
            }
        }
        for (node, things) in &scope.content {
            for ((t, ak), _) in things.iter().flat_map(|t| self.core.aspects_of(t)) {
                aspects.push((*node, *t, ak.clone()));
            }
        }
        aspects.sort();
        aspects.dedup();
        aspects
    }

    /// The lowerer's own cover (spec/validity.md §1.7, Own cover): the frontier lists every
    /// received commit of the lowered nodes this node still holds, so only what it no longer
    /// holds the ID of needs another word. For each aspect `scope` puts in question whose state
    /// holds a live write of a lowered node that stands only through a cover (a session write
    /// of the node, or a commit-form write, whose commit is not held here: forgotten under a
    /// cover, or never received), this node writes a fresh compaction snapshot from its whole
    /// state, which the frontier names. An aspect this node may not snapshot writes none.
    pub(crate) fn own_cover(&mut self, scope: &LoweringScope) -> Result<BTreeSet<CommitId>> {
        let mut by_aspect: BTreeMap<(Tid, Ak), BTreeSet<Tid>> = BTreeMap::new();
        for (node, t, ak) in self.scope_aspects(scope) {
            // an own cover is a content snapshot (spec/wire.md §4 field 13)
            if crate::retention::snapshot::compacted(&ak) && !osis_schema::core_types::is_role_class(ak.as_str()) && !ak.ephemeral() {
                by_aspect.entry((t, ak)).or_default().insert(node);
            }
        }
        self.run(|tx| {
            let mut named = BTreeSet::new();
            for ((t, ak), nodes) in &by_aspect {
                if !crate::retention::snapshot::carried_only(tx, t, ak, &|x| nodes.contains(x), None)? {
                    continue;
                }
                if crate::retention::snapshot::may_snapshot(tx, t, ak, false, tx.core.peek_ts())? == crate::engine::write::MayWrite::Yes
                    && let Some(s) = crate::retention::snapshot::write_own_cover(tx, t, ak)?
                {
                    named.insert(s);
                }
            }
            Ok(named)
        })
    }

    /// `frontier`, the plain-content commits it lists (what addenda may list, received last
    /// first) and the requests it lists (received last first): what `fit` leaves out when it is
    /// over the list bound, in that order.
    pub(crate) fn frontier_and_requests(&mut self, scope: &LoweringScope, as_of: Time) -> Result<(Frontier, Vec<CommitId>, Vec<CommitId>)> {
        let admin_class = |ak: &Ak| is_role_class(ak.as_str()) || ak.admin_only();
        let aspects = self.scope_aspects(scope);
        self.run(|tx| {
            let mut f = Frontier::default();
            // (received, commit) of the plain-content commits: those addenda may list
            let mut content: Vec<(std::cmp::Reverse<u64>, CommitId)> = Vec::new();
            for (node, t, ak) in aspects.iter().cloned() {
                let plain = !admin_class(&ak);
                for c in tx.core.held_on(&(t, ak.clone())) {
                    let Some(m) = tx.core.ix.commits.get(&c) else { continue };
                    if m.view.author == node && m.received.0 <= as_of.0 {
                        f.commits.insert(c);
                        if plain && m.view.kind != osis_commit::Kind::Role && !m.view.purges {
                            content.push((std::cmp::Reverse(m.received.0), c));
                        }
                    }
                }
            }
            // a request's right ends with the role unless the frontier lists it (spec/history.md
            // §2): one this node received stays rightful, whatever became of its body and on
            // whatever aspect its own delta lies
            let mut requests = Vec::new();
            for (node, things) in &scope.roles {
                for pc in crate::retention::requests_resting_on(tx.core, node, things) {
                    let Some(m) = tx.core.ix.commits.get(&pc) else { continue };
                    if m.received.0 <= as_of.0 {
                        f.commits.insert(pc);
                        requests.push((std::cmp::Reverse(m.received.0), pc));
                    }
                }
            }
            requests.sort();
            requests.dedup();
            content.sort();
            content.dedup();
            Ok((f, content.into_iter().map(|x| x.1).collect(), requests.into_iter().map(|x| x.1).collect()))
        })
    }
}

impl Engine {
    /// The writers' rule (spec/validity.md §1.8 The list, notes/write-path.md §1 L3) over `list`,
    /// what this node received resting on the grants `ops` lower on `target`: the commits with
    /// no grant writes all named; those with grant writes all named where, so named, every
    /// lowering of `ops` has an unbounded span; else each, in the order received, named where
    /// no lowering's span with it named is nothing or shorter than without it. Spans are read in
    /// this node's own walk over what it holds, trusting the lowering (`trial_spans`). Cost: a
    /// timeline copy and walk per grant-class commit, only where a span is bounded.
    pub(crate) fn writers_list(&self, target: Tid, ops: &[osis_perm::GrantOp], list: BTreeSet<CommitId>) -> BTreeSet<CommitId> {
        let core = &self.core;
        let who = core.tid();
        // the lowerings: a self-removal beside them ends its own hop, so has no span to keep
        let lowering: Vec<bool> = ops.iter().map(|o| o.holder != Holder::Thing(who)).collect();
        if !lowering.contains(&true) {
            return list;
        }
        let ts = crate::flows::now_ts(core);
        let none: crate::engine::write::Records<'_> = &|_| None;
        let Some((listed, direct, _)) = crate::engine::write::path_with(core, who, none, &target, osis_perm::Need::Role(osis_base::Role::Admin), ts) else { return list };
        let key = core.created(&who).and_then(osis_base::CreationRecord::key).unwrap_or(osis_base::SignKey([0; 32]));
        let tl = core.timelines();
        let (mut classed, base): (Vec<CommitId>, Vec<CommitId>) = list.into_iter().partition(|c| tl.role_commit(c).is_some());
        classed.sort_by_key(|c| (core.ix.commits.get(c).map(|m| m.received), *c));
        let spans = |l: &[CommitId]| {
            let r = osis_perm::RoleCommit { id: TRIAL, ts, author: who, key, listed: listed.clone(), direct, frontier: Some(std::sync::Arc::new(osis_perm::Frontier::new(l.iter().copied()))), ops: ops.to_vec() };
            trial_spans(core, r).into_iter().zip(&lowering).filter(|(_, l)| **l).map(|(s, _)| s).collect::<Vec<_>>()
        };
        writers_keep(base, &classed, spans).into_iter().collect()
    }
}

/// The ID a lowering not yet written stands under in a trial walk (`trial_spans`).
const TRIAL: CommitId = CommitId([0xff; 32]);

/// The spans of lowering `r`'s writes (`Timeline::span`) in this node's walk over what it holds
/// with `r` added, trusted beside its trust set.
fn trial_spans(core: &Core, r: osis_perm::RoleCommit) -> Vec<osis_perm::paths::Span> {
    struct With<'a> {
        core: &'a Core,
        r: osis_perm::Held,
    }
    impl osis_perm::HeldSet for With<'_> {
        fn created(&self, t: &Tid) -> Option<osis_base::CreationRecord> {
            osis_perm::HeldSet::created(self.core, t)
        }
        fn signed_as(&self, author: &Tid) -> Vec<CommitId> {
            let mut out = osis_perm::HeldSet::signed_as(self.core, author);
            if *author == self.r.author {
                out.push(self.r.id);
            }
            out
        }
        fn commit(&self, id: &CommitId) -> Option<osis_perm::Held> {
            if *id == self.r.id { Some(self.r.clone()) } else { osis_perm::HeldSet::commit(self.core, id) }
        }
    }
    let writes: Vec<osis_perm::WriteId> = (0..r.ops.len()).map(|k| osis_perm::WriteId(r.id, k as u32)).collect();
    let held = osis_perm::Held { id: r.id, ts: r.ts, author: r.author, key: r.key, parts: Vec::new(), role: Some(std::sync::Arc::new(r)), carriers: Vec::new() };
    let mut tl: osis_perm::Timeline = (**core.timelines()).clone();
    let mut trust = tl.trust();
    trust.extend(writes.iter().copied());
    tl.set_trust(&trust);
    tl.update(&With { core, r: held }, &BTreeSet::from([TRIAL]), &BTreeSet::new());
    writes.iter().map(|w| tl.span(w)).collect()
}

/// L3's procedure (notes/write-path.md §1) over `base` (named whatever) and `classed` (in the order
/// received), `spans(list)` the lowerings' spans with `list` named: everything where every span
/// is unbounded with everything named; else `base`, then each of `classed` kept iff with it named
/// no span is nothing or shorter than without it.
fn writers_keep(base: Vec<CommitId>, classed: &[CommitId], mut spans: impl FnMut(&[CommitId]) -> Vec<osis_perm::paths::Span>) -> Vec<CommitId> {
    use osis_perm::paths::Span;
    let all: Vec<CommitId> = base.iter().chain(classed).copied().collect();
    if classed.is_empty() || spans(&all).iter().all(|s| *s == Span::Never) {
        return all;
    }
    let mut kept = base;
    let mut now = spans(&kept);
    for c in classed {
        kept.push(*c);
        let with = spans(&kept);
        if with.iter().zip(&now).all(|(w, n)| *w != Span::Nothing && w >= n) {
            now = with;
        } else {
            kept.pop();
        }
    }
    kept
}

/// Leaves out of frontier `f` as many of `out` (in order) as it takes to fit `max` encoded bytes
/// (spec/validity.md §1.7 Frontier): first the plain-content commits received last, which the
/// lowerer's own addenda list instead (`flows::addenda`), then the purge requests received last,
/// each losing its right, so that requests never make a role holder impossible to lower (a
/// hostile holder's flood is what it received last). What is over `max` without them stays over:
/// `build` refuses it.
pub(crate) fn fit(f: &mut Frontier, out: &[CommitId], max: usize) {
    let size = |f: &Frontier| osis_base::cbor::encoded_len(&osis_schema::Codec::to_value(f));
    let each = osis_base::cbor::encoded_len(&osis_base::Value::bytes(&[0u8; 32]));
    let mut left = out.iter();
    let mut now = size(f);
    while now > max {
        for _ in 0..(now - max).div_ceil(each) {
            let Some(c) = left.next() else { return };
            f.commits.remove(c);
        }
        now = size(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    // spec/validity.md §1.7 Frontier: over the bound the requests received last go first, never another
    // listed commit; with none left it stays over, for `build` to refuse.
    #[test]
    fn frontier_over_the_bound_leaves_out_requests() {
        let id = |i: u32| {
            let mut b = [0u8; 32];
            b[..4].copy_from_slice(&i.to_be_bytes());
            CommitId(b)
        };
        let size = |f: &Frontier| osis_base::cbor::encoded_len(&osis_schema::Codec::to_value(f));
        let all = Frontier { commits: (0..2000).map(id).collect() };
        let requests: Vec<CommitId> = (1000..2000).rev().map(id).collect();
        let mut f = all.clone();
        fit(&mut f, &requests, size(&all));
        assert_eq!(f, all, "it fits");
        let max = size(&Frontier { commits: (0..1500).map(id).collect() });
        fit(&mut f, &requests, max);
        assert!(size(&f) <= max);
        assert_eq!(f.commits, (0..1500).map(id).collect::<BTreeSet<_>>(), "the oldest requests stay");
        fit(&mut f, &requests, 100);
        assert_eq!(f.commits, (0..1000).map(id).collect::<BTreeSet<_>>(), "only requests go");
    }
}

/// What a lowering puts in question, per author: the things its commits resting on the lowered
/// grants write (`scope_of`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct LoweringScope {
    /// Author -> things whose role-class and admin-only aspects the frontier lists its commits on.
    pub roles: BTreeMap<Tid, BTreeSet<Tid>>,
    /// Author -> things on whose every aspect the frontier lists its commits.
    pub content: BTreeMap<Tid, BTreeSet<Tid>>,
}

/// What lowering the grants `grants` (holder, target) puts in question (spec/validity.md §1.7
/// Frontier): every commit with a part resting on one of them. Of those held, their authors and
/// the things they write (a grant-class part by its path, a delta along it:
/// `osis_perm::paths::Paths::resting`). Of those not held (forgotten under a cover, or never
/// received: Own cover), who could have signed one and where: whatever reaches the holder by held
/// grants and records, on whatever the target reaches. The frontier lists each author's received
/// commits on those things: every commit resting on the grants, and those of the same authors
/// there along other paths, which a list names to no effect.
///
/// A key's grant (k, S) holds up only commits signed by k as S (its key hop): their author is S.
pub(crate) fn scope_of(core: &Core, grants: &[(osis_base::Holder, Tid)]) -> LoweringScope {
    let mut scope = LoweringScope::default();
    for (holder, target) in grants {
        for c in core.timelines().paths().resting(holder, target) {
            let Some(m) = core.ix.commits.get(&c) else { continue };
            let things: BTreeSet<Tid> = m.view.aspects.iter().map(|a| a.tid).collect();
            scope.roles.entry(m.view.author).or_default().extend(things.iter().copied());
            scope.content.entry(m.view.author).or_default().extend(things);
        }
        let below = core.ix.held.reach(&BTreeSet::from([*target]));
        let authors = match holder {
            osis_base::Holder::Thing(h) => core.ix.held.upstream(&BTreeSet::from([*h])),
            osis_base::Holder::Key(_) => BTreeSet::from([*target]),
        };
        for author in authors {
            scope.roles.entry(author).or_default().extend(below.iter().copied());
            scope.content.entry(author).or_default().extend(below.iter().copied());
        }
    }
    scope
}

#[cfg(test)]
mod writers_rule {
    #![allow(clippy::unwrap_used)]
    use crate::flows::Lowering;
    use crate::rotation::tests::{grant, synced, target_thing};
    use osis_base::{CommitId, Role, Tid, Time};

    // spec/validity.md §1.8 The list, notes/write-path.md §1 L3 (as roles-model
    // `the_writers_rule_leaves_out_what_ends_the_removers_path_sooner`): owner M grants H admin
    // until 20 s on and X admin. X grants B admin, ends B's admin at 8 s and H's at 7 s; H removes
    // X at 6 s. H's list names X's grant of B and its end of B's (its own path ends at 20 s either
    // way) and leaves out X's end of H's admin (with it named, H's path ends at 7 s): trusting its
    // own removal, H stays admin until 20 s. Fails with everything named: H's admin ends at 7 s.
    #[test]
    fn the_removers_list_leaves_out_what_ends_its_own_path_sooner() {
        let mut lp = synced(4);
        let tids: Vec<Tid> = (0..4).map(|i| lp.peers[i].engine.tid()).collect();
        let (h, x, b) = (tids[1], tids[2], tids[3]);
        let g = target_thing(&mut lp, 0);
        let t0 = lp.peers[0].engine.core.now().0;
        let until = |s: u64| osis_schema::core_types::Grant { until: Some(Time(t0 + s * 1_000)), ..grant(Role::Admin) };
        lp.peers[0].engine.grant(&g, &h, &until(20)).unwrap();
        lp.peers[0].engine.grant(&g, &x, &grant(Role::Admin)).unwrap();
        lp.sync_all().unwrap();
        lp.advance(1_000);
        let last = |d: crate::flows::Done| -> CommitId { *d.commits.last().unwrap() };
        let gb = last(lp.peers[2].engine.grant(&g, &b, &grant(Role::Admin)).unwrap());
        lp.advance(1_000);
        let eb = last(lp.peers[2].engine.lower(&g, &Lowering { holder: b, new: Some(until(8)), retain: None }).unwrap());
        let short = last(lp.peers[2].engine.lower(&g, &Lowering { holder: h, new: Some(until(7)), retain: None }).unwrap());
        lp.sync_all().unwrap();
        lp.advance(3_000);
        let e = &mut lp.peers[1].engine;
        assert_eq!(e.roster(&g).get(&h).and_then(|g| g.until), Some(Time(t0 + 7_000)), "X ended H's admin at 7 s");
        let r = last(e.lower(&g, &Lowering { holder: x, new: None, retain: None }).unwrap());
        let listed: Vec<CommitId> = e.core.ix.commits.get(&r).unwrap().view.frontier.as_ref().unwrap().commits().to_vec();
        assert!(listed.contains(&gb) && listed.contains(&eb), "kept: {listed:?}");
        assert!(!listed.contains(&short), "left out: {listed:?}");
        let roster = e.roster(&g);
        assert!(!roster.contains_key(&x), "{roster:?}");
        assert_eq!(roster.get(&h).and_then(|g| g.until), Some(Time(t0 + 20_000)), "H stands until 20 s");
    }
}
