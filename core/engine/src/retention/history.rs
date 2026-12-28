//! Accessible history (spec/history.md §3): when a delta of an aspect leaves it, by the thing's
//! settings and stamps alone. The one door: keep bounds (`bounds`), listing, undo, the compaction
//! trigger, permanence and node-sync's kept bodies all ask here.
//!
//! A delta is in history while every setting in force since its own `ts` keeps it: so only the
//! run of settings keeping the AK's history up to the current one counts (`Kept::run`), and one
//! made before that run is out for good, whatever is set later. Role aspects
//! have no setting: each body is kept `ROLE_KEEP` (compactor policy, not history); `purge.0` has
//! none.

use crate::engine::State;
use osis_base::format::ROLE_KEEP_MS;
use osis_base::{Ak, CommitId, Tid, Time, Ts};
use osis_commit::FOREVER;
use std::sync::Arc;

/// When a body never leaves history.
pub(crate) const NEVER: u64 = u64::MAX;

/// What history keeps of one aspect of a thing (`of`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The settings in force from the last one that kept no history of the AK (or from the first)
    /// up to the current one: from when each, and how long after it is replaced it keeps a write
    /// (`osis_commit::retention::keeps`; `FOREVER`: for good). Empty: no history.
    run: Arc<[(Ts, u64)]>,
    /// Fixed retention: `ROLE_KEEP` after replaced (role parts).
    role: bool,
}

/// What history keeps of the bodies of `(tid, ak)`: the AK's setting timeline over the thing's
/// held valid settings, a memo of what it read. O(the thing's held settings) when computed.
pub(crate) fn of(core: &State, tid: &Tid, ak: &Ak) -> Kept {
    let a = ak.as_str();
    if osis_schema::core_types::is_role_aspect(a) {
        return Kept { role: true, ..Kept::default() };
    }
    if osis_commit::retention::fixed_purge_by(a).is_some() {
        return Kept::default();
    }
    core.retained.setting_timelines.get(&(*tid, ak.clone()), || timeline(core, tid, ak))
}

/// `of` computed: each held valid setting's entry for `ak`, runs merged.
fn timeline(core: &crate::engine::State, tid: &Tid, ak: &Ak) -> Kept {
    let all = crate::apply::validity::settings(core, tid);
    steps_of(&all, |s| s.entry(ak))
}

/// The run of the entries `entry` picks from each of `all`, in order.
fn steps_of(all: &crate::apply::validity::Settings, entry: impl Fn(&osis_schema::core_types::RetentionSetting) -> Option<&osis_schema::core_types::RetentionEntry>) -> Kept {
    let mut run: Vec<(Ts, u64)> = Vec::new();
    for (p, s) in all.iter() {
        match osis_commit::retention::keeps(entry(s)) {
            0 => run.clear(),
            d if run.last().is_some_and(|l| l.1 == d) => {}
            d => run.push((p.ts, d)),
        }
    }
    Kept { run: run.into(), role: false }
}

/// Whether delta `a` of `h` is permanent (spec/history.md §8): durable, no expiry, an aspect with
/// no fixed retention, and never leaving history whenever it is replaced. It leaves by
/// purge request, and leaves its header behind for good.
pub(crate) fn permanent(core: &State, h: &osis_commit::Header, a: &osis_commit::AspectEntry) -> bool {
    h.ephemeral.is_none() && a.expires.is_none() && !a.purge_on_replace && osis_commit::retention::fixed_purge_by(a.ak.as_str()).is_none() && of(core, &a.tid, &a.ak).forever(h.ts)
}

/// Whether valid replaced setting `c` of `tid`, held or dropped as covered (its entries kept,
/// `Dropped::setting`), is kept for the timeline (spec/history.md §3 Settings kept): while an
/// older valid setting is held as a body (`validity::setting_body_held`), so settings go oldest
/// first and the timeline never has a gap, and while it is in the run of some AK (each AK a held
/// setting names, and the default for every other), as a delta written under it may still be in
/// history. O(settings x named AKs).
pub(crate) fn setting_kept(core: &crate::engine::State, tid: &Tid, c: &CommitId) -> bool {
    let all = crate::apply::validity::settings(core, tid);
    let Some(at) = all.iter().find(|(p, _)| p.commit == *c).map(|x| x.0.ts) else { return false };
    // (a snapshot of a setting stands at its place: neither older nor what replaces it)
    let Some(next) = all.iter().map(|n| n.0.ts).find(|ts| *ts > at) else { return false };
    if all.iter().take_while(|x| x.0.ts < at).any(|(p, _)| crate::apply::validity::setting_body_held(core, tid, &p.commit)) {
        return true;
    }
    let named: std::collections::BTreeSet<Ak> = all.iter().flat_map(|(_, s)| s.rules.keys().cloned()).filter(|ak| osis_commit::retention::fixed_purge_by(ak.as_str()).is_none()).collect();
    let within = |k: &Kept| k.since().is_some_and(|s| s < next);
    // AKs no held setting names: under the default, whatever they are
    named.iter().any(|ak| within(&of(core, tid, ak))) || within(&steps_of(&all, |s| s.default.as_ref()))
}

impl Kept {
    /// Since when every setting in force keeps history: a delta stamped before is in none.
    /// `None`: the current setting keeps none, or has none.
    pub(crate) fn since(&self) -> Option<Ts> {
        self.run.first().map(|s| s.0)
    }

    /// Whether a delta written at `written` may be in history.
    pub(crate) fn may_hold(&self, written: Ts) -> bool {
        self.since().is_some_and(|s| s <= written)
    }

    /// The wall ms before which a delta written at `written` and replaced at `replaced` (`None`:
    /// live; a fire: its own `ts`) is in history; 0: not in it. A role body: until when it is
    /// kept.
    pub(crate) fn leaves(&self, written: Ts, replaced: Option<Ts>) -> u64 {
        if self.role {
            return replaced.unwrap_or(written).wall_ms().0.saturating_add(ROLE_KEEP_MS);
        }
        match replaced {
            _ if !self.may_hold(written) => 0,
            None => NEVER,
            Some(r) => self.out_at(r),
        }
    }

    /// When a delta of the run replaced at `r` leaves: the first moment from `r` at which the
    /// setting in force keeps it no more, so a later setting keeps nothing that left. Monotone:
    /// deltas leave in replaced order.
    pub(super) fn out_at(&self, r: Ts) -> u64 {
        if self.role {
            return r.wall_ms().0.saturating_add(ROLE_KEEP_MS);
        }
        let k = self.run.partition_point(|(t, _)| *t <= r).saturating_sub(1);
        for (j, &(from, d)) in self.run.iter().enumerate().skip(k) {
            let until = r.wall_ms().0.saturating_add(d);
            // a shorter setting, past its time as it comes
            let start = from.max(r).wall_ms().0;
            let next = self.run.get(j + 1).map(|s| s.0);
            if d < FOREVER && next.is_none_or(|e| Ts::make(Time(until.max(start)), 0).is_some_and(|t| t < e)) {
                return until.max(start);
            }
        }
        match self.run.is_empty() {
            true => 0,
            false => NEVER,
        }
    }

    /// Whether when a body was replaced decides anything of it (only then is it dated,
    /// `bounds::part_replaced_at`).
    pub(crate) fn dated(&self) -> bool {
        self.role || self.keeps()
    }

    /// Whether the aspect has history.
    pub(crate) fn keeps(&self) -> bool {
        !self.run.is_empty()
    }

    /// Whether a delta written at `written` never leaves history, whenever it is replaced.
    pub(crate) fn forever(&self, written: Ts) -> bool {
        self.leaves(written, Some(written)) >= FOREVER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(w: u64, l: u64) -> Ts {
        Ts::make(Time(w), l).unwrap()
    }

    fn kept(run: &[(Ts, u64)]) -> Kept {
        Kept { run: run.into(), role: false }
    }

    const DAY: u64 = 86_400_000;

    // spec/history.md §3 Accessible history: live, for good; replaced at r, until r + D; never one
    // written before the run
    #[test]
    fn one_setting() {
        let k = kept(&[(ts(10, 0), 50)]);
        assert_eq!(k.leaves(ts(20, 0), None), NEVER);
        assert_eq!(k.leaves(ts(20, 0), Some(ts(70, 0))), 120);
        assert_eq!((k.leaves(ts(5, 0), None), k.leaves(ts(5, 0), Some(ts(70, 0)))), (0, 0));
        assert_eq!(kept(&[]).leaves(ts(20, 0), None), 0);
        let role = Kept { role: true, ..Kept::default() };
        assert_eq!((role.leaves(ts(5, 0), None), role.leaves(ts(5, 0), Some(ts(70, 0)))), (5 + ROLE_KEEP_MS, 70 + ROLE_KEEP_MS));
    }

    // spec/history.md §3: leaving is final; a setting that shortens acts at once; deltas leave in
    // replaced order
    #[test]
    fn leaving_is_final() {
        let r = ts(DAY, 0);
        let grown_late = kept(&[(ts(0, 0), 2 * DAY), (ts(4 * DAY, 0), FOREVER)]);
        assert_eq!(grown_late.out_at(r), 3 * DAY);
        let grown_in_time = kept(&[(ts(0, 0), 2 * DAY), (ts(2 * DAY, 0), FOREVER)]);
        assert_eq!(grown_in_time.out_at(r), NEVER);
        let shorter = kept(&[(ts(0, 0), FOREVER), (ts(2 * DAY, 0), DAY / 2)]);
        assert_eq!(shorter.out_at(r), 2 * DAY, "past its time as the setting comes");
        assert_eq!(shorter.out_at(ts(2 * DAY - 1, 0)), 2 * DAY + DAY / 2 - 1);
        let out: Vec<u64> = (0..6 * 24).map(|h| grown_late.out_at(ts(h * DAY / 24, 0))).collect();
        assert!(out.is_sorted());
    }
}
