//! The thing-level history judgment (spec/history.md §3 The setting): history is set per thing by
//! `retention^.0`, never per write, and judged by the aspect's setting timeline: the held valid
//! settings in `(ts, id)` order, each in force from its own stamp until the next one's. One aspect
//! of one thing. Stamps (`Setting::ts`, `Body::ts`) and moments (replaced, now) share one scale.
//! `Outcome` (`model.rs`) judges every replaced body by `out`; `Eager` and `history` here are the
//! greenfield small worlds `tests/it/spec_thing_history.rs` checks.
//!
//! The rule: a replaced body is in history at a moment only while every setting in force since it
//! was replaced kept it then, so leaving history is final whatever is set later; before the first
//! held setting none is in force (no history). A body with a dead write stamped before the end of
//! a setting purging on replace (`purge_end`) is under purge on replace: never history. Both read
//! the timeline the node holds; nothing is carried from one setting to the next.

pub type Ms = u64;
pub const NEVER: Ms = u64::MAX;

/// What a setting says for the aspect (its own entry, else the default, else `None`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Opt {
    /// No history promised.
    None,
    /// Kept `after` ms past replaced and/or until `until`, the later (`until` `NEVER`: for good).
    Keep { after: Ms, until: Ms },
    /// Purge on replace.
    Purge,
}

/// A valid held setting: in force from `ts` until the next held one by `(ts, id)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Setting {
    pub ts: Ms,
    pub id: u32,
    pub opt: Opt,
}

/// What a node judges by (the design, and the negative controls the tests show fail).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The timeline: every setting in force since the replacement keeps it; purge on replace
    /// against the stamps of the body's writes.
    Timeline,
    /// The newest setting alone decides, purge on replace by it alone (a later setting shows
    /// again what left, and purged content once purge on replace is turned off).
    CurrentAlone,
    /// The timeline, but purge on replace against the body's replaced-at (which a node holding
    /// fewer bodies dates later).
    PurgeByReplaced,
}

/// `settings` in `(ts, id)` order.
fn sorted(settings: &[Setting]) -> Vec<Setting> {
    let mut s = settings.to_vec();
    s.sort();
    s
}

/// Until when a setting purging on replace was in force (0: none; `NEVER`: the newest does):
/// the stamp of the setting after the last purging one.
pub fn purge_end(settings: &[Setting]) -> Ms {
    let s = sorted(settings);
    let mut end = 0;
    for (i, x) in s.iter().enumerate() {
        if x.opt == Opt::Purge {
            end = s.get(i + 1).map_or(NEVER, |n| n.ts);
        }
    }
    end
}

/// A register write: body `id` stamped `ts` (stamps distinct). `fire`: a signal's, replaced
/// when written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Body {
    pub ts: Ms,
    pub id: u32,
    pub fire: bool,
}

/// When `b` was replaced, from the bodies held: a fire at its own `ts`, a value at the `ts` of
/// the earliest held body stamped after it (spec/history.md §1 Bodies and deaths); `None`: live.
pub fn replaced_at(held: &[Body], b: &Body) -> Option<Ms> {
    if b.fire {
        return Some(b.ts);
    }
    held.iter().filter(|o| !o.fire && (o.ts, o.id) > (b.ts, b.id)).map(|o| o.ts).min()
}

/// Whether value body `b`, replaced at `r`, is under purge on replace by `settings`: written (or,
/// under `Rule::PurgeByReplaced`, replaced) before the end of the last purge on replace. Writers
/// cover it at once and every node drops it once covered.
pub fn under_purge(settings: &[Setting], rule: Rule, b: &Body, r: Ms) -> bool {
    if b.fire {
        return false;
    }
    match rule {
        Rule::Timeline => b.ts < purge_end(settings),
        Rule::PurgeByReplaced => r < purge_end(settings),
        Rule::CurrentAlone => sorted(settings).last().is_some_and(|s| s.opt == Opt::Purge),
    }
}

/// The deadline setting option `o` gives a body replaced at `r` (0: none; a fire's purge on
/// replace reads as no history).
fn deadline(o: Opt, r: Ms) -> Ms {
    match o {
        Opt::Keep { after, until } => r.saturating_add(after).max(until),
        _ => 0,
    }
}

/// The moment `b`, replaced at `r`, leaves history by `settings` (at `r`: never in it).
pub fn out(settings: &[Setting], rule: Rule, b: &Body, r: Ms) -> Ms {
    if under_purge(settings, rule, b, r) {
        return r;
    }
    let s = sorted(settings);
    if rule == Rule::CurrentAlone {
        return s.last().map_or(r, |x| deadline(x.opt, r).max(r));
    }
    let Some(k) = s.iter().rposition(|x| x.ts <= r) else { return r };
    for j in k..s.len() {
        let start = if j == k { r } else { s[j].ts };
        let d = deadline(s[j].opt, r);
        if d <= start {
            return start;
        }
        match s.get(j + 1) {
            Some(n) if d >= n.ts => {}
            _ => return d,
        }
    }
    r
}

/// Whether `b`, replaced at `r`, is in history at `now`: it leaves later than it was replaced
/// (one replaced under no history or purge on replace never is: AMBIGUITIES 68), and not yet.
pub fn kept(settings: &[Setting], rule: Rule, b: &Body, r: Ms, now: Ms) -> bool {
    let o = out(settings, rule, b, r);
    o > r && now < o
}

/// Until when live body `b` is kept (spec/history.md §3 Kept while live): while a replacement of
/// it then would be kept by the newest setting. A D: for good; a T alone: to T; else 0 (a cover
/// drops it at once); 0 too for one written before purge on replace ended.
pub fn live_until(settings: &[Setting], rule: Rule, b: &Body) -> Ms {
    // a live body's replacement would come now, after every setting held
    if under_purge(settings, rule, b, NEVER) {
        return 0;
    }
    match sorted(settings).last().map(|s| s.opt) {
        Some(Opt::Keep { after, .. }) if after > 0 => NEVER,
        Some(Opt::Keep { until, .. }) => until,
        _ => 0,
    }
}

/// The history a node holding `settings` and `held` shows at `now`.
pub fn history(settings: &[Setting], rule: Rule, held: &[Body], now: Ms) -> Vec<u32> {
    let mut v: Vec<u32> = held.iter().filter(|b| replaced_at(held, b).is_some_and(|r| kept(settings, rule, b, r, now))).map(|b| b.id).collect();
    v.sort();
    v
}

/// The oracle of what purge on replace promises, from the whole world: `b` was replaced (by every
/// body written) while the setting then in force by stamp (every setting written) purged on
/// replace. Read from the past the nodes may not keep.
pub fn purged(all_settings: &[Setting], all: &[Body], b: &Body) -> bool {
    let Some(r) = replaced_at(all, b) else { return false };
    !b.fire && sorted(all_settings).iter().rev().find(|x| x.ts <= r).is_some_and(|x| x.opt == Opt::Purge)
}

/// A node that drops every body the moment it is out (the earliest any rule allows) and takes no
/// copy of a body that is out. It dates by what it holds: a dropped body dates nothing
/// (spec/history.md §1 Bodies and deaths).
#[derive(Clone, Debug, Default)]
pub struct Eager {
    pub settings: Vec<Setting>,
    pub held: Vec<Body>,
    pub dropped: Vec<u32>,
}

impl Eager {
    pub fn setting(&mut self, s: Setting, rule: Rule, now: Ms) {
        self.settings.push(s);
        self.act(rule, now);
    }
    pub fn body(&mut self, b: Body, rule: Rule, now: Ms) {
        if self.dropped.contains(&b.id) || self.held.contains(&b) {
            return;
        }
        self.held.push(b);
        self.act(rule, now);
    }
    pub fn act(&mut self, rule: Rule, now: Ms) {
        let held = self.held.clone();
        let settings = self.settings.clone();
        let dropped = &mut self.dropped;
        self.held.retain(|b| {
            let gone = replaced_at(&held, b).is_some_and(|r| out(&settings, rule, b, r) <= now);
            if gone {
                dropped.push(b.id);
            }
            !gone
        });
    }
    pub fn history(&self, rule: Rule, now: Ms) -> Vec<u32> {
        history(&self.settings, rule, &self.held, now)
    }
}
