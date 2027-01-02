//! What is found by a held commit's record (`Meta`): every change to what a part holds or how it
//! is judged goes through here, so the indexes derived from the record stay exact. They find
//! commits and decide nothing: any author's header can list any aspect.
//!
//! A caller says what it holds of a part now (`Core::put_meta`), or that the commit goes (`Core::take_meta`), and what was
//! kept of the body in memory goes here with it: a snapshot's row, what it says of keys, the setting it makes. The caller's
//! are the bytes (the record without the part, its leftover, shredded), the links they freed (`retention::freed`) and the
//! aspect's state, rebuilt.
//!
//! What perm reads of a commit (`apply::validity::reading`) moves here alone (`Held::touch_commit`), but for its grant writes.

use super::facts::Fact;
use super::{Core, DropFor, Dropped, Gives, HeldSnapshot, Hold, Meta, edits};
use crate::retention::snapshot::Carried;
use osis_base::{Ak, CommitId, Tid, Ts};
use std::collections::BTreeSet;

/// Asked for by every change of what is filed here (`maps::Sole`).
pub struct Filing(());

/// The commits voided by overlapping session ranges.
pub struct Void(());

impl Fact for Void {
    const PREFIX: &'static [u8] = b"o/";
    type Map = super::maps::JSet<CommitId>;
    type By = ();
}

/// The aspects of `m`'s parts not held (`Indexes::missing`).
fn missing_of(m: &Meta) -> BTreeSet<(Tid, Ak)> {
    m.view.aspects.iter().enumerate().filter(|(ai, _)| m.missing(*ai)).map(|(_, a)| (a.tid, a.ak.clone())).collect()
}

/// The coverers the dropped parts of `m` name (`Dropped::covered_by`).
fn covers_of(m: &Meta) -> BTreeSet<CommitId> {
    m.dropped_parts().flat_map(|(_, d)| d.covered_by.iter().copied()).collect()
}

impl Core {
    /// Sets `id`'s meta: every change to what a part holds goes through here or `take_meta`, so
    /// the indexes derived from it stay exact. What the body of a part held until now gave goes, but for
    /// a setting its drop keeps (`index_kept_settings`).
    pub(crate) fn put_meta(&mut self, id: CommitId, m: Meta) {
        // scale checks: each call walks every part of the commit
        osis_base::costs::count("meta: parts indexed", m.view.aspects.len() as u64);
        let had = self.ix.commits.get(&id).map(missing_of).unwrap_or_default();
        let now = missing_of(&m);
        self.index_missing(&id, &had, &now);
        let gone: Vec<usize> = self.ix.commits.get(&id).map(|was| (0..was.parts()).filter(|ai| was.holds(*ai) && !m.holds(*ai)).collect()).unwrap_or_default();
        for a in gone.into_iter().filter_map(|ai| m.view.aspects.get(ai)) {
            self.forget_snapshot(&a.tid, &a.ak, &id);
            crate::keys::forget_part(&mut self.st.ix, &id, a.ak.as_str());
        }
        self.ix.supersedable.follow(&id, &m, true);
        // (a snapshot's header never says so, `Header::validate`: its row is by what it carries, `note_snapshot`)
        for a in m.header.aspects.iter().filter(|a| a.purge_on_replace) {
            self.ix.on_replace.own(Filing(())).insert((a.tid, a.ak.clone()), (m.view.ts, id));
        }
        if m.view.purges {
            self.ix.requests.own(Filing(())).insert(id);
        }
        let had = self.ix.commits.get(&id).map(covers_of).unwrap_or_default();
        self.index_covers(&id, &had, &covers_of(&m));
        self.touches.note(&id, &m);
        self.ix.held.touch_commit(Filing(()), id);
        let parts = m.parts();
        self.ix.commits.insert(id, m);
        crate::retention::drops::follow(&mut self.st.ix, &id, parts);
        self.index_kept_settings(&id);
        self.update_perm();
    }

    /// Takes commit `id` out of all that is found by its record or was given by its parts: the mirror of
    /// `put_meta`, `index_commit` and what applying it noted. The caller gives perm the change (`update_perm`).
    pub(crate) fn take_meta(&mut self, id: &CommitId) -> Option<Meta> {
        let m = self.ix.commits.remove(id)?;
        crate::retention::drops::follow(&mut self.st.ix, id, m.parts());
        self.ix.held.touch_commit(Filing(()), *id);
        osis_base::costs::count("meta: parts indexed", m.view.aspects.len() as u64);
        let had = missing_of(&m);
        self.index_missing(id, &had, &BTreeSet::new());
        self.ix.supersedable.follow(id, &m, false);
        for a in m.header.aspects.iter().filter(|a| a.purge_on_replace) {
            self.ix.on_replace.own(Filing(())).remove(&(a.tid, a.ak.clone()), &(m.view.ts, *id));
        }
        self.ix.requests.own(Filing(())).remove(id);
        self.index_covers(id, &covers_of(&m), &BTreeSet::new());
        self.touches.note(id, &m);
        let v = &m.view;
        if v.made {
            self.ix.unmade.own(Filing(())).remove(&v.by.actor, id);
        }
        for a in &v.aspects {
            let k = (a.tid, a.ak.clone());
            self.ix.by_aspect.own(Filing(())).remove(&k, &(v.ts, *id));
            self.ix.by_thing.own(Filing(())).remove(&a.tid, &(v.ts, *id));
            if !self.ix.by_aspect.contains_key(&k) {
                self.ix.aspect_things.own(Filing(())).remove(&a.ak, &a.tid);
            }
            if v.form.counted() && v.kind.has_own_writes() && a.lo < a.hi {
                self.ix.ranges.own(Filing(())).remove(&(a.tid, a.ak.clone(), v.form.own_source(v.author, *id)), &(a.lo, *id));
            }
            self.forget_snapshot(&a.tid, &a.ak, id);
            if a.ak.as_str() == osis_commit::retention::RETENTION {
                crate::apply::validity::forget_setting(self, &a.tid, id);
            }
        }
        edits::unindex_commit(self, id, v);
        crate::keys::forget_commit(&mut self.st.ix, id);
        self.ix.void.take(Void(()), id);
        self.ix.held.remove(id);
        Some(m)
    }

    /// Commit `id` is void. The caller gives perm the change (`update_perm`).
    pub(crate) fn void(&mut self, id: &CommitId) {
        self.ix.void.put(Void(()), *id, ());
        self.ix.held.touch_commit(Filing(()), *id);
    }

    /// Every held commit is given to perm at its next update (an open).
    pub(crate) fn touch_all(&mut self) {
        let ids: Vec<CommitId> = self.ix.commits.keys().copied().collect();
        ids.into_iter().for_each(|id| self.ix.held.touch_commit(Filing(()), id));
    }

    /// Forgets snapshot `id` of `(tid, ak)` as its body goes: its index entry is derived from
    /// the body (spec/history.md §8), which a rebuild cannot read, and it carries nothing from here on
    /// (`retention::snapshot::carried`).
    fn forget_snapshot(&mut self, tid: &Tid, ak: &Ak, id: &CommitId) {
        let k = (*tid, ak.clone());
        let at = self.held_snapshots(&k).find(|x| x.1 == *id).map(|x| (x.0, x.1));
        if let Some(at) = at {
            self.ix.snapshots.own(Filing(())).remove(&k, &at);
            self.ix.on_replace.own(Filing(())).remove(&k, &at);
        }
    }

    /// Moves commit `id` in `Indexes::missing` and `lacking` from aspects `was` to `now` (`missing_of`).
    fn index_missing(&mut self, id: &CommitId, was: &BTreeSet<(Tid, Ak)>, now: &BTreeSet<(Tid, Ak)>) {
        for k in was.difference(now) {
            self.ix.missing.own(Filing(())).remove(k, id);
        }
        for k in now.difference(was) {
            self.ix.missing.own(Filing(())).insert(k.clone(), *id);
        }
        let lacking = self.ix.lacking.own(Filing(()));
        if now.is_empty() { lacking.remove(id) } else { lacking.insert(*id) };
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

    /// What reads which parts of commit `id` are valid here follows (call after setting `Meta::valid`).
    pub fn index_validity(&mut self, id: &CommitId) {
        let Some(m) = self.st.ix.commits.get(id) else { return };
        let parts = m.parts();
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
            let has: Vec<crate::engine::Point> = self.st.ix.retention.get(&a.tid).map(|l| l.keys().filter(|p| p.commit == *id).copied().collect()).unwrap_or_default();
            match m.hold(ai) {
                Some(Hold::Body | Hold::Leftover { .. }) => {}
                Some(Hold::Dropped(Dropped { why: DropFor::Cover, setting: Some((ts, s)), .. })) => {
                    let p = crate::engine::Point { ts: *ts, author: m.header.author(), commit: *id };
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
    core.ix.held.touch_commit(Filing(()), *id);
    core.update_perm();
}

/// Adds a commit to the per-aspect and session range indexes.
pub(crate) fn index_commit(core: &mut Core, id: &CommitId, h: &super::View) {
    for a in &h.aspects {
        core.ix.by_aspect.own(Filing(())).insert((a.tid, a.ak.clone()), (h.ts, *id));
        core.ix.by_thing.own(Filing(())).insert(a.tid, (h.ts, *id));
        core.ix.aspect_things.own(Filing(())).insert(a.ak.clone(), a.tid);
        if h.form.counted() && h.kind.has_own_writes() && a.lo < a.hi {
            core.ix.ranges.own(Filing(())).insert((a.tid, a.ak.clone(), h.form.own_source(h.author, *id)), (a.lo, *id), a.hi);
        }
    }
    if h.made && core.ix.inner_authors.get(id).is_none() {
        core.ix.unmade.own(Filing(())).insert(h.by.actor, *id);
    }
    edits::index_commit(core, id, h);
}

/// Who made commit `id` is opened (`keys::seeds::InnerAuthors`).
pub(crate) fn made(core: &mut Core, id: &CommitId) {
    let Some(f) = core.ix.commits.get(id).map(|m| m.view.by.actor) else { return };
    core.ix.unmade.own(Filing(())).remove(&f, id);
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
