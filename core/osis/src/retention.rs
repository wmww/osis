//! What a thing keeps of replaced content (its setting), in the API's time types; the engine's
//! counts in plain milliseconds.

use osis_base::{Ak, Value};
use osis_schema::{Codec, PathError};
use std::time::Duration;

fn ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

/// How long a thing keeps its writes as history (`RetentionEntry::history`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum History {
    /// For good: who wrote each change, and when, stays provable until a purge.
    Forever,
    /// For this long after something replaces the write; a fire, after it is made. Zero keeps
    /// nothing, and is written as `None`.
    AfterReplaced(Duration),
}

fn history_from(h: osis_schema::History) -> History {
    match h {
        osis_schema::History::Forever => History::Forever,
        osis_schema::History::AfterReplaced(d) => History::AfterReplaced(Duration::from_millis(d)),
    }
}

/// Canonical: a zero duration is `None`.
fn history_into(h: History) -> Option<osis_schema::History> {
    match h {
        History::Forever => Some(osis_schema::History::Forever),
        History::AfterReplaced(d) => Some(ms(d)).filter(|d| *d > 0).map(osis_schema::History::AfterReplaced),
    }
}

/// What a thing keeps of one aspect's replaced content, and the expiry its writes get
/// (`RetentionSetting`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetentionEntry {
    /// How long the aspect's writes are history, listed by `Osis::writes` and open to undo: `None`,
    /// the default, not at all. A write is history only if every setting since it was made keeps
    /// it: one made under `None` never is, whatever is set later.
    pub history: Option<History>,
    /// How long after it is written a write expires unless it says otherwise; none: the schema's
    /// default. Only the writer reads it: a write keeps the expiry it was written with.
    pub expires: Option<Duration>,
    /// A writer refuses to replace a fire here (`replace` is `Invalid`). Only the writer reads
    /// it: an edit written anyway is honored.
    pub refuse_replace: bool,
    /// A write here is gone from every node once something replaces it, whatever `history` says:
    /// the old value cannot be read back or undone. Every change to such a write costs more than
    /// under history alone; rarely the right choice. A write carries this from when it is made, as
    /// it does its expiry: changing it leaves earlier writes as they are.
    pub purge_on_replace: bool,
}

impl From<RetentionEntry> for osis_schema::core_types::RetentionEntry {
    fn from(r: RetentionEntry) -> osis_schema::core_types::RetentionEntry {
        let history = r.history.and_then(history_into);
        osis_schema::core_types::RetentionEntry { history, expires: r.expires.map(ms), r#final: r.refuse_replace, purge_on_replace: r.purge_on_replace }
    }
}

impl From<&osis_schema::core_types::RetentionEntry> for RetentionEntry {
    fn from(r: &osis_schema::core_types::RetentionEntry) -> RetentionEntry {
        RetentionEntry { history: r.history.map(history_from), expires: r.expires.map(Duration::from_millis), refuse_replace: r.r#final, purge_on_replace: r.purge_on_replace }
    }
}

/// What a thing keeps of replaced content and what a removal from it leaves behind: the value of
/// `core::RETENTION`, written whole and read like any aspect by an admin of the thing. What
/// is in history when it changes stays for as long as the new one says; what has left history, or
/// was never in it, does not come back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RetentionSetting {
    /// The entry for each aspect named.
    pub rules: std::collections::BTreeMap<Ak, RetentionEntry>,
    /// The entry for every aspect not in `rules`; none: nothing is kept there.
    pub default: Option<RetentionEntry>,
    /// A holder removed from the thing retains a read-only copy, unless its remover says otherwise
    /// (`SetRoleOpts::retain_copy`).
    pub retain_copies: bool,
    /// A strong reference in a version or fire this thing still holds in its history keeps its
    /// target held, as one in a current value does, so restoring the version finds what it names.
    /// Its writers can keep a target held for as long as the history keeps the version.
    pub history_holds_targets: bool,
}

impl RetentionSetting {
    fn core(&self) -> osis_schema::core_types::RetentionSetting {
        let rules = self.rules.iter().map(|(k, r)| (k.clone(), (*r).into())).collect();
        osis_schema::core_types::RetentionSetting { rules, retain: self.retain_copies, default: self.default.map(Into::into), history_holds_targets: self.history_holds_targets }
    }

    fn of_core(r: &osis_schema::core_types::RetentionSetting) -> RetentionSetting {
        let rules = r.rules.iter().map(|(k, x)| (k.clone(), x.into())).collect();
        RetentionSetting { rules, default: r.default.as_ref().map(Into::into), retain_copies: r.retain, history_holds_targets: r.history_holds_targets }
    }
}


impl Codec for RetentionSetting {
    fn to_value(&self) -> Value {
        self.core().to_value()
    }
    fn from_value(v: &Value) -> Result<RetentionSetting, PathError> {
        osis_schema::core_types::RetentionSetting::from_value(v).map(|r| RetentionSetting::of_core(&r))
    }
}
