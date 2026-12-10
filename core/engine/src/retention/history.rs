//! The one door to a body's history (spec/history.md §3 The setting, History): what history keeps
//! of a replaced body of an aspect of a thing, and until when. Every reader of a body's history
//! asks here: keep bounds and when a body was replaced (`bounds`), listing, undo, purge on
//! replace (`replace`), memory compaction, permanence, and node-sync's kept bodies (through
//! `Engine::part_keeps`, `permanent`). Its source is the AK's setting timeline: the thing's held
//! valid settings (`validity::settings`) in key order, each in force from its own `ts` until the
//! next one's, read for the AK (`Kept`, a memo of what it read: `Core::timelines`). A body is in
//! history only while every setting in force since its replacement kept it, and never once a
//! setting in force since its oldest dead write purged on replace; so leaving history is final,
//! whatever is set later. Replaced settings are kept while the timeline needs them
//! (`setting_kept_until`). A fixed-retention aspect has no setting: `ROLE_KEEP` after replaced for a
//! role-class aspect or `addenda.0` (compactor policy), no history for `purge.0`.

use crate::engine::State;
use crate::engine::Core;
use osis_base::format::ROLE_KEEP_MS;
use osis_base::{Ak, CommitId, Tid, Time, Ts};
use osis_commit::FOREVER;
use osis_commit::retention::Opt;
use std::sync::Arc;

/// When a body never leaves history.
pub(crate) const NEVER: u64 = u64::MAX;

/// What history keeps of the bodies of one aspect of a thing (`of`): its setting timeline.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The entry governing the AK in each held valid setting, from the setting's `ts` until the
    /// next one's (the last from then on); before the first no setting is in force. Runs of one
    /// entry are one step. Purge on replace reads as no history on a signal.
    steps: Arc<[(Ts, Opt)]>,
    /// Until when a setting purging on replace was in force (`Ts::MAX`: the last one does;
    /// `Ts::ZERO`: none did): a body with a dead write stamped before it is under purge on replace.
    purge_end: Ts,
    /// Fixed retention: `ROLE_KEEP` after replaced (role-class, `addenda.0`).
    role: bool,
}

/// What history keeps of the bodies of `(tid, ak)`: the AK's setting timeline over the thing's
/// held valid settings, a memo of what it read. O(the thing's held settings) when computed.
pub(crate) fn of(core: &State, tid: &Tid, ak: &Ak) -> Kept {
    let a = ak.as_str();
    if osis_commit::retention::role_kept(a) {
        return Kept { role: true, ..Kept::default() };
    }
    if osis_commit::retention::fixed_purge_by(a).is_some() {
        return Kept::default();
    }
    core.setting_timelines.get(&(*tid, ak.clone()), || timeline(core, tid, ak))
}

/// `of` computed: each held valid setting's entry for `ak`, runs merged.
fn timeline(core: &crate::engine::State, tid: &Tid, ak: &Ak) -> Kept {
    let all = crate::apply::validity::settings(core, tid);
    steps_of(&all, |s| s.entry(ak), ak.signal())
}

/// The timeline of the entries `entry` picks from each of `all`, in order (`signal`: purge on
/// replace reads as no history, as a fire is history from its own `ts`).
fn steps_of(all: &crate::apply::validity::Settings, entry: impl Fn(&osis_schema::core_types::RetentionSetting) -> Option<&osis_schema::core_types::RetentionEntry>, signal: bool) -> Kept {
    let mut steps: Vec<(Ts, Opt)> = Vec::new();
    let mut purge_end = Ts::ZERO;
    for (i, (p, s)) in all.iter().enumerate() {
        let o = Opt::of(entry(s));
        let o = if signal && o == Opt::Purge { Opt::None } else { o };
        if o == Opt::Purge {
            purge_end = all.get(i + 1).map_or(Ts::MAX, |n| n.0.ts);
        }
        if steps.last().is_none_or(|l| l.1 != o) {
            steps.push((p.ts, o));
        }
    }
    Kept { steps: steps.into(), purge_end, role: false }
}

/// Whether delta `a` of `h` is permanent (spec/history.md §8): durable, no expiry, an aspect with
/// no fixed retention, and a body of it replaced now would never leave history. It leaves by
/// purge request, and leaves its header behind for good.
pub(crate) fn permanent(core: &Core, h: &osis_commit::Header, a: &osis_commit::AspectEntry) -> bool {
    h.ephemeral.is_none() && h.expires.is_none() && osis_commit::retention::fixed_purge_by(a.ak.as_str()).is_none() && of(core, &a.tid, &a.ak).forever(h.ts)
}

/// Until when valid replaced setting `c` of `tid`, held or dropped as covered (its entries kept,
/// `Dropped::setting`), is kept for the timeline (wall ms; 0: neither, or not replaced;
/// spec/history.md §3 Settings kept): for good while an older valid setting is held as a body
/// (`validity::setting_body_held`), so settings go oldest first and the timeline never has a gap; else
/// while a body replaced at the end of its interval would be in history under some AK's timeline
/// (each AK a held setting names, and the default for every other), and for good while it is the
/// last purging on replace for an AK and a known part on that AK is stamped below that purge's
/// end. Whether a held body was replaced in the interval never matters, so a body arriving later,
/// replaced there, finds the setting it is judged by wherever settings are held alike. O(settings
/// x named AKs).
pub(crate) fn setting_kept_until(core: &crate::engine::State, tid: &Tid, c: &CommitId) -> u64 {
    let all = crate::apply::validity::settings(core, tid);
    let Some(j) = all.iter().position(|(p, _)| p.commit == *c) else { return 0 };
    let Some(next) = all.get(j + 1).map(|n| n.0.ts) else { return 0 };
    if all.iter().take(j).any(|(p, _)| crate::apply::validity::setting_body_held(core, tid, &p.commit)) {
        return NEVER;
    }
    let named: std::collections::BTreeSet<Ak> = all.iter().flat_map(|(_, s)| s.rules.keys().cloned()).filter(|ak| osis_commit::retention::fixed_purge_by(ak.as_str()).is_none()).collect();
    // the last purging setting of an AK (the one before the setting starting at its end), with a
    // part there stamped below that end
    let purge_pinned = |ak: &Ak, k: &Kept| {
        let end = k.purge_end;
        end != Ts::ZERO && end != Ts::MAX && all.iter().position(|x| x.0.ts == end) == Some(j + 1)
            && core.ix.by_aspect.get(&(*tid, ak.clone())).and_then(|s| s.iter().next().map(|x| x.0)).is_some_and(|w| w < end)
    };
    let mut until = 0;
    for ak in &named {
        let k = of(core, tid, ak);
        if purge_pinned(ak, &k) {
            return NEVER;
        }
        until = until.max(k.end_kept(next));
    }
    // AKs no held setting names: under the default, whatever they are
    let k = steps_of(&all, |s| s.default.as_ref(), false);
    let unnamed: Vec<Ak> = core.aspects_of(tid).map(|((_, a), _)| a.clone()).filter(|a| !named.contains(a) && osis_commit::retention::fixed_purge_by(a.as_str()).is_none()).collect();
    if unnamed.iter().any(|ak| purge_pinned(ak, &k)) {
        return NEVER;
    }
    until.max(k.end_kept(next))
}

impl Kept {
    /// When a body replaced just before `end`, and written then, leaves history: the latest any
    /// body replaced in an interval ending at `end` does (`leaves_at` is monotone in replaced-at).
    fn end_kept(&self, end: Ts) -> u64 {
        let Some(r) = end.to_u64().checked_sub(1).and_then(Ts::from_u64) else { return 0 };
        self.leaves_at(Some(r), r)
    }

    /// The wall ms before which a body replaced at `replaced`, its oldest dead write at `written`,
    /// is in history (0: never in it, as when replaced under no setting, no history or under
    /// purge on replace); `None`: not replaced, so in no history (a live body is in the state).
    /// It leaves at the first moment from its replacement at which the setting in force does not
    /// keep it, so a later setting keeps nothing that left. Monotone in `replaced`: bodies leave
    /// in replaced order.
    pub(crate) fn leaves_at(&self, replaced: Option<Ts>, written: Ts) -> u64 {
        let Some(r) = replaced else { return 0 };
        let rw = r.wall_ms().0;
        if self.role {
            return rw.saturating_add(ROLE_KEEP_MS);
        }
        if self.purge_on_replace(written) {
            return 0;
        }
        let k = self.steps.partition_point(|(t, _)| *t <= r);
        if k == 0 {
            return 0;
        }
        for (j, &(from, o)) in self.steps.iter().enumerate().skip(k - 1) {
            let first = j + 1 == k;
            let start = if first { r } else { from };
            let d = match o {
                Opt::Keep { after, until } => rw.saturating_add(after).max(until),
                _ => 0,
            };
            if d <= start.wall_ms().0 {
                return if first { 0 } else { start.wall_ms().0 };
            }
            match self.steps.get(j + 1) {
                None => return d,
                Some((e, _)) if Ts::make(Time(d), 0).is_some_and(|t| t < *e) => return d,
                Some(_) => {}
            }
        }
        0
    }

    /// Until when a live body of the aspect written at `ts` `written` is kept (spec/history.md
    /// §3 Kept while live; 0: not kept, so a cover drops it at once): while a body of it replaced
    /// now would be, by the setting in force now. A role-class body: `ROLE_KEEP` from `written`
    /// (the keys' own keeps are `retention::role_keeps`).
    pub(crate) fn live_until(&self, written: Ts) -> u64 {
        if self.role {
            return written.wall_ms().0.saturating_add(ROLE_KEEP_MS);
        }
        if self.purge_on_replace(written) {
            return 0;
        }
        match self.steps.last().map(|s| s.1) {
            Some(Opt::Keep { after, .. }) if after > 0 => NEVER,
            Some(Opt::Keep { until, .. }) => until,
            _ => 0,
        }
    }

    /// Whether when a body leaves depends on when it was replaced (only then is it dated,
    /// `bounds::part_replaced_at`): role bodies, or some setting of the timeline keeps history.
    pub(crate) fn dated(&self) -> bool {
        self.role || self.keeps()
    }

    /// Whether some setting of the timeline keeps history (`dated`, but for role bodies' fixed keep).
    pub(crate) fn keeps(&self) -> bool {
        self.steps.iter().any(|s| matches!(s.1, Opt::Keep { .. }))
    }

    /// Whether a replaced body whose oldest dead write has `ts` `written` is under purge on
    /// replace: a setting purging on replace was in force at or after `written`.
    pub(crate) fn purge_on_replace(&self, written: Ts) -> bool {
        !self.role && written < self.purge_end
    }

    /// Whether a body of the aspect may be under purge on replace.
    pub(crate) fn purges(&self) -> bool {
        !self.role && self.purge_end > Ts::ZERO
    }

    /// Until when a setting purging on replace was in force (`Ts::ZERO`: none; `Ts::MAX`: the
    /// last one does): a body none of whose dead writes has a `ts` before it is under purge on
    /// replace by no setting.
    pub(crate) fn purge_end(&self) -> Ts {
        self.purge_end
    }

    /// Whether a body written at `ts` `written` is in history at wall ms `now` whenever it was
    /// replaced by then (it is replaced no earlier than written; bodies leave in replaced
    /// order, so replaced at `written` it leaves first). Judged without dating it.
    pub(crate) fn kept_whenever_replaced(&self, written: Ts, now: u64) -> bool {
        self.leaves_at(Some(written), written) > now
    }

    /// Whether a body written at `ts` `written`, replaced at any time, would never leave
    /// history.
    pub(crate) fn forever(&self, written: Ts) -> bool {
        self.leaves_at(Some(written), written) >= FOREVER
    }

    /// `leaves_at` of a body written at `ts` `written` replaced at any time, where that is one
    /// bound whenever it was replaced: kept for good (`forever`; a role body's setting keeps none).
    pub(crate) fn forever_bound(&self, written: Ts) -> Option<u64> {
        match self.steps.last().map(|s| s.1) {
            Some(Opt::Keep { until, .. }) if self.forever(written) => Some(until),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts(w: u64, l: u64) -> Ts {
        Ts::make(Time(w), l).unwrap()
    }

    fn kept(steps: &[(Ts, Opt)], purge_end: Ts) -> Kept {
        Kept { steps: steps.into(), purge_end, role: false }
    }

    const DAY: u64 = 86_400_000;

    #[test]
    fn role_bodies_keep_role_keep() {
        let role = Kept { role: true, ..Kept::default() };
        assert!(role.dated() && !role.keeps() && !role.purges());
        assert_eq!(role.leaves_at(Some(ts(20, 0)), Ts::ZERO), 20 + ROLE_KEEP_MS);
        assert_eq!(role.leaves_at(None, Ts::ZERO), 0);
        assert_eq!(role.live_until(ts(20, 0)), 20 + ROLE_KEEP_MS);
    }

    // spec/history.md §3 In history: one setting keeps a body replaced at r while t < max(r + D, T)
    #[test]
    fn one_setting() {
        let z = Ts::ZERO;
        let k = kept(&[(ts(1, 0), Opt::Keep { until: 100, after: 50 })], z);
        assert_eq!(k.leaves_at(None, z), 0);
        assert_eq!(k.live_until(z), NEVER);
        assert_eq!(k.leaves_at(Some(ts(20, 0)), z), 100);
        assert_eq!(k.leaves_at(Some(ts(70, 0)), z), 120);
        // replaced before any setting: no setting was in force, so never in history
        assert_eq!(k.leaves_at(Some(ts(0, 5)), z), 0);
        let p = kept(&[(ts(1, 0), Opt::Purge)], Ts::MAX);
        assert!(p.purge_on_replace(ts(20, 0)) && !p.keeps() && !p.dated());
        assert_eq!(p.leaves_at(Some(ts(20, 0)), ts(20, 0)), 0);
        assert_eq!(p.live_until(z), 0);
    }

    // spec/history.md §3 In history: leaving history is final. Replaced on day 1 under two days of
    // history, set to forever on day 4: out on day 3, whatever is set later; set to forever on day
    // 2 (heard when it may be), kept for good. Shrinking acts at once.
    #[test]
    fn leaving_is_final() {
        let two = Opt::Keep { after: 2 * DAY, until: 0 };
        let forever = Opt::Keep { after: 0, until: FOREVER };
        let r = Some(ts(DAY, 0));
        let w = ts(0, 1);
        let grown_late = kept(&[(ts(0, 0), two), (ts(4 * DAY, 0), forever)], Ts::ZERO);
        assert_eq!(grown_late.leaves_at(r, w), 3 * DAY);
        let grown_in_time = kept(&[(ts(0, 0), two), (ts(2 * DAY, 0), forever)], Ts::ZERO);
        assert_eq!(grown_in_time.leaves_at(r, w), FOREVER);
        let shrunk = kept(&[(ts(0, 0), forever), (ts(2 * DAY, 0), Opt::None)], Ts::ZERO);
        assert_eq!(shrunk.leaves_at(r, w), 2 * DAY);
        let shrunk_to_window = kept(&[(ts(0, 0), forever), (ts(2 * DAY, 0), Opt::Keep { after: DAY / 2, until: 0 })], Ts::ZERO);
        assert_eq!(shrunk_to_window.leaves_at(r, w), 2 * DAY, "past its window by then: out at once");
        assert_eq!(shrunk_to_window.leaves_at(Some(ts(2 * DAY - 1, 0)), w), 2 * DAY + DAY / 2 - 1);
        // bodies leave in replaced order
        let mut last = 0;
        for d in 0..6 * DAY / 1000 {
            let l = grown_late.leaves_at(Some(ts(d * 1000, 0)), w);
            assert!(l >= last || l == 0);
            last = last.max(l);
        }
    }

    // spec/history.md §3 Purge on replace: one way, by the oldest dead write's `ts`: what is written
    // while a setting purging on replace is in force, or before it, never becomes history, by `ts`
    // order (also a write in the end's own ms before it)
    #[test]
    fn purge_on_replace_by_written() {
        let forever = Opt::Keep { after: 0, until: FOREVER };
        let end = ts(30, 1);
        let f = kept(&[(ts(10, 0), Opt::Purge), (end, forever)], end);
        assert!(f.purges() && f.purge_on_replace(ts(29, 9)) && f.purge_on_replace(ts(30, 0)) && !f.purge_on_replace(end));
        assert_eq!(f.leaves_at(Some(ts(40, 0)), ts(30, 0)), 0);
        assert_eq!(f.leaves_at(Some(ts(40, 0)), end), FOREVER);
        assert!(f.forever(end) && !f.forever(ts(30, 0)));
        assert_eq!(f.live_until(ts(30, 0)), 0);
    }
}
