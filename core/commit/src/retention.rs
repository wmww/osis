//! Retention and expiry: fixed tables, write defaults, keep bounds (spec/history.md §2, spec/history.md §9).

use crate::header::FOREVER;
use crate::Error;
use osis_base::Ts;
use osis_schema::core_types::{is_role_aspect, RetentionEntry};
use osis_schema::{AspectDefaults, History, PurgeBy};

/// The fixed purge-by of what has fixed retention: `admin`.
pub const ROLE_PURGE_BY: PurgeBy = PurgeBy::Admin;

/// The purge-by of every delta of an ephemeral commit: `writer` (spec/commits.md §2).
pub const EPHEMERAL_PURGE_BY: PurgeBy = PurgeBy::Writer;

/// The AK of the creation record.
pub const CREATED: &str = osis_schema::core_types::CREATED.as_str();

/// The AK of what a role commit writes of its thing's keys in the clear.
pub const KEYS: &str = osis_schema::core_types::KEYS.as_str();

/// The AK of a thing's grants.
pub const ROLES: &str = osis_schema::core_types::ROLES.as_str();

/// The AK of a thing's actors.
pub const ACTOR: &str = osis_schema::core_types::ACTOR.as_str();

/// The AK of the seeds of a thing's actors.
pub const SEEDS: &str = osis_schema::core_types::SEEDS.as_str();

/// The AK of new keys of an actor.
pub const SUCCESSION: &str = osis_schema::core_types::SUCCESSION.as_str();

/// The AK of what a vouch writes (spec/actors.md §5).
pub const VOUCHES: &str = osis_schema::core_types::VOUCHES.as_str();

/// The AK of a thing's history setting (spec/history.md §3 The setting).
pub const RETENTION: &str = osis_schema::core_types::RETENTION.as_str();

/// The AK of what carries a purge request on each thing it names.
pub const PURGE: &str = osis_schema::core_types::PURGE.as_str();

/// Fixed purge-by of an AK, if it has one (role aspects, `purge.0`): no
/// setting governs it.
pub fn fixed_purge_by(ak: &str) -> Option<PurgeBy> {
    (is_role_aspect(ak) || ak == PURGE).then_some(ROLE_PURGE_BY)
}

/// Purge-by of a write: the fixed one, else the commit's override, else the schema's default
/// for the AK, else the untyped default (`admin`). An override that disagrees with a
/// fixed purge-by is refused.
pub fn write_purge_by(ak: &str, defaults: Option<&AspectDefaults>, set: Option<PurgeBy>) -> Result<PurgeBy, Error> {
    match (fixed_purge_by(ak), set) {
        (Some(f), Some(s)) if f != s => Err(Error::Build("purge-by of this aspect is fixed")),
        (Some(f), _) => Ok(f),
        (None, Some(s)) => Ok(s),
        (None, None) => Ok(defaults.map(|d| d.purge_by).unwrap_or_default()),
    }
}

/// Whether a setting's entry is one a writer can follow (spec/history.md §3 The setting): an
/// expiry and a history's duration each above 0 and below forever.
pub fn entry_fits(e: &RetentionEntry) -> bool {
    let fits = |d: u64| d > 0 && d < FOREVER;
    let history = match e.history {
        Some(History::AfterReplaced(d)) => fits(d),
        _ => true,
    };
    history && e.expires.is_none_or(fits)
}

/// Purge-by of a snapshot's delta (spec/history.md §2): its history is the thing's setting.
pub const SNAPSHOT_PURGE_BY: PurgeBy = PurgeBy::Writer;

/// Expiry of a write: the one set (`Some(None)`: never), else the schema's default duration from the write's `ts`.
/// Aspects with fixed retention never expire. A T above 2^63 - 1 is refused.
pub fn write_expires(ak: &str, ts: Ts, defaults: Option<&AspectDefaults>, set: Option<Option<u64>>) -> Result<Option<u64>, Error> {
    if fixed_purge_by(ak).is_some() {
        return Ok(None);
    }
    let t = match set {
        Some(t) => t,
        None => defaults.and_then(|d| d.expires).map(|dur| ts.wall_ms().0.checked_add(dur).ok_or(Error::Build("expiry out of range"))).transpose()?,
    };
    if t.is_some_and(|t| t > FOREVER) {
        return Err(Error::Build("expiry out of range"));
    }
    // a `ts` ahead of the clock (a peer's fast clock read) has passed a short expiry: just after it
    Ok(t.map(|t| t.max(ts.wall_ms().0.saturating_add(1))))
}

/// For how many ms after it is replaced a setting's entry keeps a write (`FOREVER`: for good; 0,
/// as with no entry: no history; spec/history.md §3 The setting).
pub fn keeps(e: Option<&RetentionEntry>) -> u64 {
    match e.and_then(|e| e.history) {
        Some(History::Forever) => FOREVER,
        Some(History::AfterReplaced(d)) => d,
        None => 0,
    }
}
