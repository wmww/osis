//! Receipts (spec/validity.md §1.7 Words, notes/permissions.md, When a role ends): what a lowering's
//! list names, by commit ID only. A held commit counts as received at its meta's receipt
//! time. Pending and parked commits are not received; snapshot frontiers and `Absorbed` are no
//! receipts (spec/crdt.md §8).

use crate::engine::Engine;
use crate::error::Result;
use osis_base::{ActorId, Ak, CommitId, Tid, Time};
use osis_schema::core_types::{CommitList, is_role_aspect};
use std::collections::{BTreeMap, BTreeSet};

impl Engine {
    /// The list a lowering stamped now must embed (spec/validity.md §1.7 Words), by commit ID:
    /// per aspect the scope puts in question and per lowered node, that node's commits this
    /// node received by `as_of` (at their meta's receipt time; bodies held, dropped or compacted
    /// alike; memory commits as durable ones, a forgotten one not received); and, where it falls
    /// below write, its held commits acting for that thing; and every purge request whose role
    /// may rest on a role it puts in question (`retention::requests_resting_on`). This node's own receipts only. A lowering stamps it as
    /// of now; an earlier `as_of` gives the list as of then.
    pub fn list(&mut self, scope: &LoweringScope, as_of: Time) -> Result<CommitList> {
        Ok(self.list_and_requests(scope, as_of)?.0)
    }

    /// `list_and_requests` fitted to the list bound (`fit`): what is left out of content the
    /// lowerer's own vouches name instead.
    pub(crate) fn list_fitted(&mut self, scope: &LoweringScope, as_of: Time, keep: &BTreeSet<CommitId>) -> Result<CommitList> {
        let (mut f, content, requests) = self.list_and_requests(scope, as_of)?;
        f.commits.extend(keep.iter().copied());
        let out: Vec<CommitId> = content.into_iter().chain(requests).filter(|c| !keep.contains(c)).collect();
        fit(&mut f, &out, self.core.faults.list_bound.unwrap_or(osis_commit::MAX_LIST_BYTES));
        Ok(f)
    }

    /// The (lowered node, thing, aspect) triples `scope` puts in question (spec/validity.md
    /// §1.4): role and admin-only (`^`) aspects for a fall below admin, every aspect for a
    /// fall below write.
    fn scope_aspects(&self, scope: &LoweringScope) -> Vec<(ActorId, Tid, Ak)> {
        let admin_class = |ak: &Ak| is_role_aspect(ak.as_str()) || ak.admin_only();
        let mut aspects: Vec<(ActorId, Tid, Ak)> = Vec::new();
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

    /// The lowerer's own cover (spec/validity.md §1.7, Own cover): the list names every
    /// received commit of the lowered nodes this node still holds, so only what it no longer
    /// holds the ID of needs another word. For each aspect `scope` puts in question whose state
    /// holds a live write of a lowered node that stands only through a cover (a session write
    /// of the node, or a commit-form write, whose commit is not held here: forgotten under a
    /// cover, or never received), this node writes a fresh snapshot from its whole
    /// state as `by`, the lowerer, which the list names. An aspect this node may not snapshot writes none.
    pub(crate) fn own_cover(&mut self, scope: &LoweringScope, by: ActorId) -> Result<BTreeSet<CommitId>> {
        let mut by_aspect: BTreeMap<(Tid, Ak), BTreeSet<ActorId>> = BTreeMap::new();
        for (node, t, ak) in self.scope_aspects(scope) {
            // an own cover is a content snapshot (spec/wire.md §4 field 12)
            if crate::retention::snapshot::compacted(&ak) && !osis_schema::core_types::is_role_aspect(ak.as_str()) && !ak.ephemeral() {
                by_aspect.entry((t, ak)).or_default().insert(node);
            }
        }
        self.run(|tx| {
            let mut named = BTreeSet::new();
            for ((t, ak), nodes) in &by_aspect {
                if !crate::retention::snapshot::carried_only(tx, t, ak, &|x| nodes.contains(x), None)? {
                    continue;
                }
                if crate::retention::snapshot::may_snapshot(tx.core, t, ak) == crate::engine::write::MayWrite::Yes
                    && let Some(s) = crate::retention::snapshot::write_snapshot(tx, t, ak, false, None, false, Some(by))?
                {
                    named.insert(s);
                }
            }
            Ok(named)
        })
    }

    /// `list`, the plain-content commits it lists (received last
    /// first) and the requests it lists (received last first): what `fit` leaves out when it is
    /// over the list bound, in that order.
    pub(crate) fn list_and_requests(&mut self, scope: &LoweringScope, as_of: Time) -> Result<(CommitList, Vec<CommitId>, Vec<CommitId>)> {
        let admin_class = |ak: &Ak| is_role_aspect(ak.as_str()) || ak.admin_only();
        let aspects = self.scope_aspects(scope);
        self.run(|tx| {
            let mut f = CommitList::default();
            // (received, commit) of the plain-content commits
            let mut content: Vec<(std::cmp::Reverse<u64>, CommitId)> = Vec::new();
            for (node, t, ak) in aspects.iter().cloned() {
                let plain = !admin_class(&ak);
                for c in tx.core.held_on(&(t, ak.clone())) {
                    let Some(m) = tx.core.ix.commits.get(&c) else { continue };
                    if m.view.by.actor == node && m.received.0 <= as_of.0 {
                        f.commits.insert(c);
                        if plain && m.view.kind != osis_commit::Kind::Role && !m.view.purges {
                            content.push((std::cmp::Reverse(m.received.0), c));
                        }
                    }
                }
            }
            // what a request may purge ends with the role unless the list names it (spec/history.md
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
            // the successions by which what those did after is taken (spec/actors.md §4.2)
            for node in scope.roles.keys() {
                let went = tx.core.perm().keys(node).actors().goes_by(node);
                f.commits.extend(went.into_iter().filter(|s| tx.core.ix.successions.get(s).is_some_and(|h| h.received <= as_of.0)).map(CommitId::from));
            }
            // and what asks for its own word of the commits those name (spec/validity.md §1.7 Words): theirs fall with them
            let named: BTreeSet<CommitId> = f.commits.iter().flat_map(|c| crate::flows::vouches::asking_named(&tx.core.st, c)).collect();
            for x in named {
                let Some(m) = tx.core.ix.commits.get(&x).filter(|m| m.received.0 <= as_of.0) else { continue };
                if f.commits.insert(x) && m.view.purges {
                    requests.push((std::cmp::Reverse(m.received.0), x));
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
    /// What of `list`, the commits this node received resting on the grants `grants` (actor, target) that `author` lowers, the
    /// list names (spec/validity.md §1.8).
    pub(crate) fn writers_list(&self, author: ActorId, target: Tid, leaves: bool, mut list: BTreeSet<CommitId>) -> BTreeSet<CommitId> {
        let out = self.core.perm().on(&target).unlisted(&list, &(author, target), leaves);
        list.retain(|c| !out.contains(c));
        list
    }
}

/// Leaves out of list `f` as many of `out` (in order) as it takes to fit `max` encoded bytes
/// (spec/validity.md §1.7 Words): first the plain-content commits received last, which the
/// lowerer's own vouches name instead (`flows::vouches`), then the purge requests received last, so
/// that requests never make an actor impossible to lower (a
/// hostile actor's flood is what it received last). What is over `max` without them stays over:
/// `build` refuses it.
pub(crate) fn fit(f: &mut CommitList, out: &[CommitId], max: usize) {
    let size = |f: &CommitList| osis_base::cbor::encoded_len(&osis_schema::Codec::to_value(f));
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

    // spec/validity.md §1.7 Words: over the bound the requests received last go first, never another
    // listed commit; with none left it stays over, for `build` to refuse.
    #[test]
    fn a_list_over_the_bound_leaves_out_requests() {
        let id = |i: u32| {
            let mut b = [0u8; 32];
            b[..4].copy_from_slice(&i.to_be_bytes());
            CommitId(b)
        };
        let size = |f: &CommitList| osis_base::cbor::encoded_len(&osis_schema::Codec::to_value(f));
        let all = CommitList { commits: (0..2000).map(id).collect() };
        let requests: Vec<CommitId> = (1000..2000).rev().map(id).collect();
        let mut f = all.clone();
        fit(&mut f, &requests, size(&all));
        assert_eq!(f, all, "it fits");
        let max = size(&CommitList { commits: (0..1500).map(id).collect() });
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
    /// Author -> things whose role and admin-only aspects the list names its commits on.
    pub roles: BTreeMap<ActorId, BTreeSet<Tid>>,
    /// Author -> things on whose every aspect the list names its commits.
    pub content: BTreeMap<ActorId, BTreeSet<Tid>>,
}

/// What lowering the grants `grants` (actor, target) puts in question (spec/validity.md §1.7 Words): every commit of each
/// actor with a part on its target.
pub(crate) fn scope_of(grants: &[(ActorId, Tid)]) -> LoweringScope {
    let mut scope = LoweringScope::default();
    for (actor, target) in grants {
        scope.roles.entry(*actor).or_default().insert(*target);
        scope.content.entry(*actor).or_default().insert(*target);
    }
    scope
}
