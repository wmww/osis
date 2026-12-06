//! Forks as a filter (spec/permissions.md §5.4; notes/forks-design.md): a node's sides turn
//! into the held commits that do not exist for it, and the walk reads only what exists. The
//! walk holds what exists; what the sides filter out is read back in from a `Source` for as long
//! as a reading needs it and taken out again, so every reading here leaves the walk as it found
//! it. Two mechanisms: the walk's lowering rule runs for every removal; the filter takes out
//! only a recorded dispute's other side (R sided against; what R contests, sided with).

use super::{Changed, Commit, Content, Counts, Paths, Status, Store};
use crate::types::WriteId;
use osis_base::{CommitId, Role};
use std::collections::{BTreeMap, BTreeSet};

/// A node's recorded sides, by the walk's part IDs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sides {
    pub with: BTreeSet<WriteId>,
    pub against: BTreeSet<WriteId>,
    /// Commits filtered while their side stands that the node no longer holds: what names one
    /// is filtered as what names a held filtered commit is.
    pub gone: BTreeSet<CommitId>,
}

impl Sides {
    fn with_also(&self, r: impl IntoIterator<Item = WriteId>) -> Sides {
        let mut s = self.clone();
        s.with.extend(r);
        s
    }
    fn sided(&self) -> BTreeSet<WriteId> {
        self.with.union(&self.against).copied().collect()
    }
}

/// What a node's sides filter out of what it holds, and the lowerings it sides with that are
/// void (the walk over what exists does not apply them).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filtered {
    pub commits: BTreeSet<CommitId>,
    pub void: BTreeSet<WriteId>,
}

/// The node's held set as the filter reads it beyond the walk.
pub trait Source {
    /// Held commit `id` as the walk reads it, with the held snapshots carrying it (`None`: not
    /// held, or nothing of it read).
    fn commit(&self, id: &CommitId) -> Option<(Commit, Vec<WriteId>)>;
    /// The held commits naming commit `id`, the commits `gone` out (`id` among them)
    /// (spec/permissions.md §5.4 Filter: a keyset carrying it; a commit naming an epoch or salt
    /// its rotation writes that no commit outside `gone` writes).
    fn naming(&self, id: &CommitId, gone: &BTreeSet<CommitId>) -> Vec<CommitId>;
}

impl<S: Store> Paths<S> {
    /// What `sides` filter out of the held set: what the walk holds, and `filtered` (held
    /// commits it does not hold, read in from `src` for the reading). The walk is left as found.
    pub fn filter(&mut self, filtered: &BTreeSet<CommitId>, sides: &Sides, src: &dyn Source) -> Filtered {
        let aside: Vec<Commit> = filtered.iter().filter(|c| !self.holds(c)).filter_map(|c| src.commit(c)).map(|x| x.0).collect();
        self.timeline.take(&aside);
        let out = self.filter_held(sides, src);
        self.timeline.set_out(&BTreeSet::new());
        self.timeline.forget(&aside.iter().map(|c| c.id).collect::<Vec<_>>());
        self.timeline.settle();
        out
    }

    /// `filter` over what the walk holds, leaving parts taken out.
    fn filter_held(&mut self, sides: &Sides, src: &dyn Source) -> Filtered {
        let held: BTreeSet<CommitId> = self.timeline.held().copied().collect();
        let against: BTreeSet<CommitId> = sides.against.iter().map(|w| w.0).filter(|c| held.contains(c)).collect();
        let mut active: BTreeSet<WriteId> = sides.with.iter().copied().filter(|w| !against.contains(&w.0) && self.timeline.key_of(w).is_some()).collect();
        let mut void = BTreeSet::new();
        loop {
            // each side's take read over what the others leave, to a fixpoint (one side taking
            // out a lowering can let another's other side take effect)
            let mut gone = against.clone();
            // what the closure starts from: each R sided against, and each commit with a
            // contested part applied in the walk it was found in
            let mut named = against.clone();
            loop {
                self.take_out(&gone);
                let mut more = BTreeSet::new();
                for r in &active {
                    more.extend(self.contested(r, &gone, &mut named).into_iter().map(|w| w.0));
                }
                more.retain(|c| !gone.contains(c));
                if more.is_empty() {
                    break;
                }
                gone.extend(more);
            }
            // the closure: what names a filtered commit does not exist. A contested lowering the
            // walk drops anyway takes nothing with it: its rotation is invalid on either side, and
            // what was written under its epochs reads as under any invalid rotation's (an honest
            // removal voiding an earlier unlisted lowering of the party it removes is no dispute)
            let mut out: BTreeSet<CommitId> = gone.union(&sides.gone).copied().collect();
            let mut stack: Vec<CommitId> = named.iter().chain(&sides.gone).copied().collect();
            while let Some(c) = stack.pop() {
                for n in src.naming(&c, &out) {
                    if gone.insert(n) {
                        out.insert(n);
                        stack.push(n);
                    }
                }
            }
            self.take_out(&gone);
            // void: every lowering sided with that the walk over what exists does not apply goes
            // at once, and the filter is read again from scratch
            let lost: Vec<WriteId> = active.iter().copied().filter(|r| gone.contains(&r.0) || !self.applies(r)).collect();
            if lost.is_empty() {
                return Filtered { commits: gone, void };
            }
            for r in lost {
                active.remove(&r);
                void.insert(r);
            }
        }
    }

    /// Takes out of the walk every part of `commits` and settles.
    fn take_out(&mut self, commits: &BTreeSet<CommitId>) {
        let parts: BTreeSet<WriteId> = commits.iter().flat_map(|c| self.timeline.parts_of(c)).collect();
        self.timeline.set_out(&parts);
        self.timeline.settle();
    }

    fn applies(&self, w: &WriteId) -> bool {
        matches!(self.status(w), Some(Status::Applied | Status::MayGrant))
    }

    /// What siding with `r` takes out (spec/permissions.md §5.4 Contested), over what the walk
    /// holds less `base`: the grant writes that took a grant down in the walk, ordered before
    /// `r` or dropping a part ordered before it, that the walk with `r`'s seeds out neither
    /// applies nor took a grant down by; then the same with the commits of those taken out, to
    /// a fixpoint. Leaves `base` taken out. Adds to `applied` the commits of those found that
    /// the walk they were found in applies.
    fn contested(&mut self, r: &WriteId, base: &BTreeSet<CommitId>, applied: &mut BTreeSet<CommitId>) -> BTreeSet<WriteId> {
        let mut out = BTreeSet::new();
        let Some(rk) = self.timeline.key_of(r) else { return out };
        let base_parts: BTreeSet<WriteId> = base.iter().flat_map(|c| self.timeline.parts_of(c)).collect();
        let seeds = self.timeline.seeds(r);
        if seeds.is_empty() {
            return out;
        }
        let without: BTreeSet<WriteId> = base_parts.union(&seeds).copied().collect();
        // per lowering found, whether the walk with `r`'s seeds out applies it or it took a
        // grant down there
        let mut kept: BTreeMap<WriteId, bool> = BTreeMap::new();
        loop {
            let gone: BTreeSet<WriteId> = out.iter().flat_map(|w: &WriteId| self.timeline.parts_of(&w.0)).chain(base_parts.iter().copied()).collect();
            self.timeline.set_out(&gone);
            self.timeline.settle();
            let took: Vec<WriteId> = self
                .timeline
                .took()
                .into_iter()
                .filter(|l| !out.contains(l))
                .filter(|l| self.timeline.key_of(l).is_some_and(|k| k < rk) || self.timeline.drops_before(l, &rk))
                .collect();
            let new: Vec<WriteId> = took.iter().copied().filter(|l| !kept.contains_key(l)).collect();
            let here: BTreeSet<CommitId> = took.iter().filter(|l| self.applies(l)).map(|l| l.0).collect();
            if !new.is_empty() {
                self.timeline.set_out(&without);
                self.timeline.settle();
                let there = self.timeline.took();
                for l in new {
                    kept.insert(l, there.contains(&l) || self.applies(&l));
                }
            }
            let more: Vec<WriteId> = took.into_iter().filter(|l| kept.get(l) == Some(&false)).collect();
            applied.extend(more.iter().map(|l| l.0).filter(|c| here.contains(c)));
            if more.is_empty() {
                self.timeline.set_out(&base_parts);
                self.timeline.settle();
                return out;
            }
            out.extend(more);
        }
    }

    /// The dispute candidates among the held parts but `sides`' (spec/permissions.md §5.4
    /// Dispute): lowerings of a grant whose holder is not the thing signing them, with a seed.
    pub fn candidates(&mut self, sides: &Sides) -> Vec<WriteId> {
        self.timeline.candidates(&sides.sided()).into_iter().map(|c| c.0).collect()
    }

    /// Makes the walk hold the held set less `to` where it holds the held set less `from`:
    /// the commits of `to` alone forgotten, those of `from` alone read in from `src`.
    fn switch_filter(&mut self, from: &BTreeSet<CommitId>, to: &BTreeSet<CommitId>, src: &dyn Source) -> Changed {
        let gone: Vec<CommitId> = to.difference(from).filter(|c| self.holds(c)).copied().collect();
        let back: Vec<(Commit, Vec<WriteId>)> = from.difference(to).filter_map(|c| src.commit(c)).collect();
        let mut carriers: BTreeMap<CommitId, Vec<WriteId>> = gone.iter().map(|c| (*c, Vec::new())).collect();
        carriers.extend(back.iter().map(|(c, by)| (c.id, by.clone())));
        let commits: Vec<Commit> = back.into_iter().map(|x| x.0).collect();
        self.sync(&[], &[], &gone, &commits, &carriers)
    }

    /// The held lowerings whose side, were it recorded with them, would change what applies,
    /// which deltas are valid, or the final roles and keys' grants (spec/permissions.md §5.4
    /// Dispute), the walk holding the held set less `filtered` (`filter` under `sides`): per
    /// candidate, the filter with it sided with, and where that differs the walk switched to it
    /// and back, the readings compared where the switch reaches; and, where two or more
    /// candidates' drops each include another candidate-shaped lowering, each of those left out
    /// in turn with the others sided with. The walk after equals the walk before.
    pub fn disputes(&mut self, filtered: &BTreeSet<CommitId>, sides: &Sides, src: &dyn Source) -> BTreeSet<WriteId> {
        self.disputes_counted(filtered, sides, src, &mut Counts::default())
    }

    /// `disputes`, counting into `counts` the work of the filters, the switches' walks and the
    /// verdicts compared.
    pub fn disputes_counted(&mut self, filtered: &BTreeSet<CommitId>, sides: &Sides, src: &dyn Source, counts: &mut Counts) -> BTreeSet<WriteId> {
        let base = self.counts();
        let mut out = BTreeSet::new();
        let cands = self.timeline.candidates(&sides.sided());
        let mut flagged = BTreeSet::new();
        for &(r, _) in &cands {
            let to = self.filter(filtered, &sides.with_also([r]), src).commits;
            if to == *filtered {
                continue;
            }
            let (flag, differs) = self.compare(filtered, &to, r, true, src, counts);
            if flag {
                flagged.insert(r);
            } else if differs {
                out.insert(r);
            }
        }
        let back: BTreeSet<WriteId> = cands.iter().filter(|c| c.1).map(|c| c.0).collect();
        if back.len() > 1 {
            let all = self.filter(filtered, &sides.with_also(back.iter().copied()), src).commits;
            self.switch_filter(filtered, &all, src);
            let rest: Vec<WriteId> = back.iter().copied().filter(|r| !out.contains(r) && !flagged.contains(r)).collect();
            for r in rest {
                let others = self.filter(&all, &sides.with_also(back.iter().copied().filter(|&x| x != r)), src).commits;
                if others == all {
                    continue;
                }
                if let (false, true) = self.compare(&all, &others, r, false, src, counts) {
                    out.insert(r);
                }
            }
            self.switch_filter(&all, filtered, src);
        }
        counts.add(&self.counts().since(&base));
        out
    }

    /// Switches the walk from the held set less `here` to it less `there` and back: whether `r`
    /// applies as a may-grant grant where sided with (`there` where `there_sides`, else here),
    /// and whether the readings differ where the switch reaches (a part or delta held on one
    /// side alone reads as neither applied nor valid on the other).
    fn compare(&mut self, here: &BTreeSet<CommitId>, there: &BTreeSet<CommitId>, r: WriteId, there_sides: bool, src: &dyn Source, counts: &mut Counts) -> (bool, bool) {
        let flag_here = self.status(&r) == Some(Status::MayGrant);
        let ch = self.switch_filter(here, there, src);
        let moved: BTreeSet<WriteId> = here.symmetric_difference(there).filter_map(|c| src.commit(c)).flat_map(|(c, _)| (0..c.parts.len() as u32).map(move |i| WriteId(c.id, i))).collect();
        let reached = self.facts.reached(&ch);
        let ids: BTreeSet<WriteId> = ch.parts.iter().chain(&reached).chain(&moved).copied().collect();
        let at_there = self.probe(&ids, &ch, counts);
        let flag_there = self.status(&r) == Some(Status::MayGrant);
        self.switch_filter(there, here, src);
        let flag = if there_sides { flag_there } else { flag_here };
        (flag, self.probe(&ids, &ch, counts) != at_there)
    }

    /// What a dispute compares, read only where a switch reaches: whether each part applies or
    /// each delta is valid, and the final role of each grant whose final value or first point
    /// moved.
    fn probe(&self, ids: &BTreeSet<WriteId>, ch: &Changed, counts: &mut Counts) -> (Vec<(bool, bool)>, Vec<Option<Role>>) {
        let read = ids.iter().map(|id| (self.applies(id), matches!(self.content_counted(id, counts), Some(Content::Valid(_))))).collect();
        let finals = ch.regrant.iter().map(|(h, e)| self.timeline.final_of(h, e)).collect();
        (read, finals)
    }
}
