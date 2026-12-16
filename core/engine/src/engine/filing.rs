//! What is found by a held commit's record (`Meta`): every change to what a part holds or how it
//! is judged goes through here, so the indexes derived from the record stay exact. They find
//! commits and decide nothing: any author's header can list any aspect.

use super::{Core, DropFor, Dropped, Gives, HeldSnapshot, Hold, Meta, edits};
use crate::retention::snapshot::Carried;
use osis_base::{Ak, CommitId, Tid, Ts};
use osis_commit::Header;
use std::collections::BTreeSet;

/// Asked for by every change of what is filed here (`maps::Sole`).
pub struct Filing(());

/// The aspects of `m`'s parts not held (`Indexes::missing`).
fn missing_of(m: &Meta) -> BTreeSet<(Ak, Tid)> {
    m.view.aspects.iter().enumerate().filter(|(ai, _)| m.missing(*ai)).map(|(_, a)| (a.ak.clone(), a.tid)).collect()
}

/// The coverers the dropped parts of `m` name (`Dropped::covered_by`).
fn covers_of(m: &Meta) -> BTreeSet<CommitId> {
    m.dropped_parts().flat_map(|(_, d)| d.covered_by.iter().copied()).collect()
}

impl Core {
    /// Sets `id`'s meta: every change to what a part holds goes through here or `take_meta`, so
    /// the indexes derived from it stay exact.
    pub(crate) fn put_meta(&mut self, id: CommitId, mut m: Meta) {
        // whether it is kept is the keep rule's (`judge_gives`): a commit new here is judged
        // below where named
        let new = match self.ix.commits.get(&id) {
            Some(o) => {
                m.set_kept(o.kept());
                false
            }
            None => true,
        };
        // scale checks: each call walks every part of the commit
        osis_base::costs::count("meta: parts indexed", m.view.aspects.len() as u64);
        let had = self.ix.commits.get(&id).map(missing_of).unwrap_or_default();
        let now = missing_of(&m);
        self.index_missing(&id, &had, &now);
        self.ix.supersedable.follow(&id, &m, true);
        for a in m.header.aspects.iter().filter(|a| a.purge_on_replace) {
            self.ix.on_replace.own(Filing(())).insert((a.tid, a.ak.clone()), (m.view.ts, id));
        }
        self.index_writes(&id, &m, true);
        let had = self.ix.commits.get(&id).map(covers_of).unwrap_or_default();
        self.index_covers(&id, &had, &covers_of(&m));
        self.touches.note(&id, &m);
        let addenda: Vec<Tid> = m.view.aspects.iter().enumerate().filter(|(ai, a)| osis_schema::core_types::is_addenda(a.ak.as_str()) && self.ix.commits.get(&id).is_some_and(|o| o.valid_at(*ai)) != m.valid_at(*ai)).map(|(_, a)| a.tid).collect();
        self.ix.held.touch_commit(id);
        // what it reads through gives with it (`judge_gives`), its parts' verdicts among the reasons
        let parts_moved = self.ix.commits.get(&id).map_or(m.parts_give(), |o| o.parts_give() != m.parts_give());
        let parts = m.parts();
        self.ix.commits.insert(id, m);
        crate::retention::drops::follow(&mut self.st.ix, &id, parts);
        self.index_kept_settings(&id);
        if new && self.ix.named_on.contains_key(&id) {
            self.judge_gives([id]);
        }
        if parts_moved {
            let from: Vec<CommitId> = self.ix.reads_from.get(&id).into_iter().flatten().copied().collect();
            self.judge_gives(from);
        }
        self.addenda_moved(&id, &addenda);
        self.update_timelines();
    }

    pub(crate) fn take_meta(&mut self, id: &CommitId) -> Option<Meta> {
        let m = self.ix.commits.remove(id)?;
        crate::retention::drops::follow(&mut self.st.ix, id, m.parts());
        self.ix.held.touch_commit(*id);
        // the sides taken in its forks go with it
        crate::sides::forget_commit(self, id);
        osis_base::costs::count("meta: parts indexed", m.view.aspects.len() as u64);
        let had = missing_of(&m);
        self.index_missing(id, &had, &BTreeSet::new());
        self.ix.supersedable.follow(id, &m, false);
        for a in m.header.aspects.iter().filter(|a| a.purge_on_replace) {
            self.ix.on_replace.own(Filing(())).remove(&(a.tid, a.ak.clone()), &(m.view.ts, *id));
        }
        self.index_writes(id, &m, false);
        self.index_covers(id, &covers_of(&m), &BTreeSet::new());
        self.touches.note(id, &m);
        Some(m)
    }

    /// Moves commit `id` in `Indexes::missing` from aspects `was` to `now` (`missing_of`).
    fn index_missing(&mut self, id: &CommitId, was: &BTreeSet<(Ak, Tid)>, now: &BTreeSet<(Ak, Tid)>) {
        for k in was.difference(now) {
            self.ix.missing.own(Filing(())).remove(k, id);
            if !self.ix.missing.contains_key(k) {
                self.ix.missing_things.own(Filing(())).remove(&k.1, &k.0);
            }
        }
        for k in now.difference(was) {
            self.ix.missing.own(Filing(())).insert(k.clone(), *id);
            self.ix.missing_things.own(Filing(())).insert(k.1, k.0.clone());
        }
    }

    /// Moves commit `id` in `Indexes::covered_under` from coverers `was` to `now` (`covers_of`).
    fn index_covers(&mut self, id: &CommitId, was: &BTreeSet<CommitId>, now: &BTreeSet<CommitId>) {
        for s in was.difference(now) {
            self.ix.covered_under.own(Filing(())).remove(s, id);
        }
        for s in now.difference(was) {
            self.ix.covered_under.own(Filing(())).insert(*s, *id);
        }
    }

    /// `ix.writes_at` for commit `id` as `m` now stands: a content commit, a snapshot included,
    /// is under each epoch a part it holds names (`add`: false, gone with its commit).
    fn index_writes(&mut self, id: &CommitId, m: &Meta, add: bool) {
        if m.view.kind.is_role() {
            return;
        }
        let named = |ai: usize| {
            let t = m.header.aspects.get(ai)?.tid;
            let w = m.header.epoch_of(&t)?;
            Some((*w.chain.last().unwrap_or(&t), w.epoch))
        };
        let now: BTreeSet<(Tid, osis_crypto::Epoch)> = (0..m.parts()).filter(|ai| add && m.holds(*ai)).filter_map(named).collect();
        for k in (0..m.parts()).filter_map(named) {
            if now.contains(&k) {
                self.ix.writes_at.own(Filing(())).insert(k, *id);
            } else {
                self.ix.writes_at.own(Filing(())).remove(&k, id);
            }
        }
    }

    /// The verdicts of commit `id`'s addenda on `things` moved: what they list is touched and
    /// judged again. Whether any was.
    fn addenda_moved(&mut self, id: &CommitId, things: &[Tid]) -> bool {
        let listed: BTreeSet<CommitId> = things.iter().filter_map(|t| self.ix.addenda.get(&(*t, *id))).flat_map(|x| x.entries.iter().flat_map(|(_, l)| l.iter().copied())).filter(|c| self.ix.commits.contains_key(c)).collect();
        for c in &listed {
            self.ix.held.touch_commit(*c);
        }
        !listed.is_empty()
    }

    /// Re-indexes which parts of commit `id` are invalid here (call after setting `Meta::valid`).
    pub fn index_validity(&mut self, id: &CommitId) {
        let Some(m) = self.st.ix.commits.get(id) else { return };
        let parts = m.parts();
        let mut addenda = Vec::new();
        for (ai, a) in m.view.aspects.iter().enumerate() {
            let k = (a.tid, a.ak.clone());
            let flipped = if m.valid_at(ai) { self.st.ix.invalid.own(Filing(())).remove(&k, id) } else { self.st.ix.invalid.own(Filing(())).insert(k.clone(), *id) };
            // an addendum's verdict is an input of the reading of what it lists against a
            // rotation (`validity::Judge::counts`)
            if flipped && osis_schema::core_types::is_addenda(a.ak.as_str()) {
                addenda.push(a.tid);
            }
        }
        if self.addenda_moved(id, &addenda) {
            self.update_timelines();
        }
        edits::index_validity(self, id);
        crate::retention::drops::follow(&mut self.st.ix, id, parts);
    }

    /// A `retention^.0` part of commit `id` dropped as covered stays in `Indexes::retention` by
    /// the setting its drop kept (`Dropped::setting`); one neither held nor so dropped is no
    /// setting (spec/history.md §3 In force). A held one is `validity::note_settings`'.
    fn index_kept_settings(&mut self, id: &CommitId) {
        let Some(m) = self.st.ix.commits.get(id) else { return };
        let mut moved = Vec::new();
        for (ai, a) in m.view.aspects.iter().enumerate().filter(|(_, a)| a.ak.as_str() == osis_commit::retention::RETENTION) {
            let has: Vec<osis_perm::Point> = self.st.ix.retention.get(&a.tid).map(|l| l.keys().filter(|p| p.commit == *id).copied().collect()).unwrap_or_default();
            match m.hold(ai) {
                Some(Hold::Body | Hold::Leftover { .. }) => {}
                Some(Hold::Dropped(Dropped { why: DropFor::Cover, setting: Some((ts, s)), .. })) => {
                    let p = osis_perm::Point { ts: *ts, node: m.header.author, commit: *id };
                    if !has.contains(&p) {
                        moved.push((a.tid, Some((p, s.clone()))));
                    }
                }
                _ if !has.is_empty() => moved.push((a.tid, None)),
                _ => {}
            }
        }
        for (t, add) in moved {
            match add {
                Some((p, s)) => crate::apply::validity::hold_setting(self, t, p, s),
                None => crate::apply::validity::forget_setting(self, &t, id),
            }
        }
    }
}

/// Notes a held snapshot of `(tid, ak)` with the frontiers and `Absorbed` its part
/// gives; what its body carries is noted once read (`note_carried`).
pub(crate) fn note_snapshot(core: &mut Core, tid: &Tid, ak: &Ak, ts: Ts, id: &CommitId, (fr, abs, facts): Gives) {
    let on_replace: BTreeSet<_> = facts.into_iter().filter(|(_, f)| f.on_replace).map(|(k, _)| k).collect();
    // keyed by (`ts`, ID), so arrival order (a rebuild's is the store's) does not show
    let k = (*tid, ak.clone());
    if !on_replace.is_empty() {
        core.ix.on_replace.own(Filing(())).insert(k.clone(), (ts, *id));
    }
    let at = core.held_snapshots(&k).find(|x| x.1 == *id).map(|x| (x.0, x.1));
    match at {
        Some(at) => {
            if let Some(x) = core.ix.snapshots.own(Filing(())).get_mut(&k, &at) {
                x.2 = fr;
                x.3 = abs;
                x.5 = on_replace;
            }
        }
        None => {
            core.ix.snapshots.own(Filing(())).insert(k, (ts, *id), (ts, *id, fr, abs, Default::default(), on_replace));
        }
    }
}

/// Notes `c`, what held snapshot `id` of `(tid, ak)` carries, from its part as held (or its
/// leftover): `retention::snapshot::Carried`. Where the writes it holds moved, so did
/// the commits it carries: the walk reads it again (`validity::reading`).
pub(crate) fn note_carried(core: &mut Core, tid: &Tid, ak: &Ak, id: &CommitId, c: Carried) {
    let k = (*tid, ak.clone());
    let Some(at) = core.held_snapshots(&k).find(|x| x.1 == *id && x.4 != c).map(|x| (x.0, x.1)) else { return };
    if let Some(x) = core.ix.snapshots.own(Filing(())).get_mut(&k, &at) {
        x.4 = c;
    }
    core.ix.held.touch_commit(*id);
    core.update_timelines();
}

/// Forgets snapshot `id` of `(tid, ak)` when its body drops: its index entry is derived from
/// the body (spec/history.md §8), which a rebuild cannot read.
pub(crate) fn forget_snapshot(core: &mut Core, tid: &Tid, ak: &Ak, id: &CommitId) {
    let k = (*tid, ak.clone());
    let at = core.held_snapshots(&k).find(|x| x.1 == *id).map(|x| (x.0, x.1));
    if let Some(at) = at {
        core.ix.snapshots.own(Filing(())).remove(&k, &at);
        core.ix.on_replace.own(Filing(())).remove(&k, &at);
        // it carries nothing from here on (`retention::snapshot::carried`)
        core.ix.held.touch_commit(*id);
        core.update_timelines();
    }
}

/// Adds a commit whose purge author is not its author to `Indexes::by_acting` (that thing, a
/// member of its path, is needed while the commit is held).
pub(crate) fn index_acting(core: &mut Core, id: &CommitId, h: &super::View) {
    // Interim (issues/stated-path-certificates.md): every listed thing of each stated path
    if let Some(x) = h.other_purge_author() {
        core.ix.by_acting.own(Filing(())).insert((x, h.author), *id);
    }
}

/// Adds a commit to the per-aspect and session range indexes, and to the commits by the write
/// epochs header `hd` names, each epoch's wait followed (`Waits::follow_named`): a content
/// commit's, which its parts wait on (a role commit's parts never do, `epoch_waits`).
pub(crate) fn index_commit(core: &mut Core, id: &CommitId, h: &super::View, hd: &Header) {
    for (t, w) in hd.epochs.iter().filter(|_| !hd.kind.is_role()) {
        let k = (*t, w.epoch);
        core.ix.by_named_epoch.own(Filing(())).insert(k, *id);
        core.waits.follow_named(k);
    }
    for a in &h.aspects {
        core.ix.by_aspect.own(Filing(())).insert((a.tid, a.ak.clone()), (h.ts, *id));
        if core.ix.aspect_things.own(Filing(())).insert(a.ak.clone(), a.tid) && a.ak.as_str() == "secrets.0" {
            core.note_boxes(a.tid);
        }
        core.ix.by_thing.own(Filing(())).insert((a.tid, h.author), *id);
        if h.purges {
            core.ix.purges_on.own(Filing(())).insert(a.tid, *id);
        }
        if h.form.counted() && h.kind.has_own_writes() && a.lo < a.hi {
            core.ix.ranges.own(Filing(())).insert((a.tid, a.ak.clone(), h.form.own_source(h.author, *id)), (a.lo, *id), a.hi);
        }
    }
    index_acting(core, id, h);
    edits::index_commit(core, id, h);
}

/// Takes commit `id`, as it was held, out of what `index_commit` and its snapshots put.
pub(crate) fn unindex_commit(core: &mut Core, id: &CommitId, m: &Meta) {
    let (h, v) = (&m.header, &m.view);
    for (t, w) in h.epochs.iter().filter(|_| !h.kind.is_role()) {
        core.ix.by_named_epoch.own(Filing(())).remove(&(*t, w.epoch), id);
    }
    for a in &v.aspects {
        let k = (a.tid, a.ak.clone());
        core.ix.by_aspect.own(Filing(())).remove(&k, &(v.ts, *id));
        if !core.ix.by_aspect.contains_key(&k) && core.ix.aspect_things.own(Filing(())).remove(&a.ak, &a.tid) && a.ak.as_str() == "secrets.0" {
            core.note_boxes(a.tid);
        }
        core.ix.invalid.own(Filing(())).remove(&k, id);
        core.ix.by_thing.own(Filing(())).remove(&(a.tid, v.author), id);
        core.ix.purges_on.own(Filing(())).remove(&a.tid, id);
        if v.form.counted() && v.kind.has_own_writes() && a.lo < a.hi {
            core.ix.ranges.own(Filing(())).remove(&(a.tid, a.ak.clone(), v.form.own_source(v.author, *id)), &(a.lo, *id));
        }
        forget_snapshot(core, &a.tid, &a.ak, id);
    }
    // Interim (issues/stated-path-certificates.md): every listed thing of each stated path
    if let Some(x) = v.other_purge_author() {
        core.ix.by_acting.own(Filing(())).remove(&(x, v.author), id);
    }
}

/// Reads back the snapshots held on `k` (an open from the persisted index).
pub(super) fn load_snapshots(core: &mut Core, k: &(Tid, Ak), held: Vec<HeldSnapshot>) {
    for s in held {
        if !s.5.is_empty() {
            core.ix.on_replace.own(Filing(())).insert(k.clone(), (s.0, s.1));
        }
        core.ix.snapshots.own(Filing(())).insert(k.clone(), (s.0, s.1), s);
    }
}
