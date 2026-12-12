//! Retention and expiry: fixed tables, write defaults, keep bounds (spec/history.md §2, spec/history.md §9).

use crate::header::{FOREVER, Header};
use crate::Error;
use osis_base::format::ROLE_KEEP_MS;
use osis_base::Ts;
use osis_schema::core_types::{is_addenda, is_role_class, RetentionEntry};
use osis_schema::{AspectDefaults, History, PurgeBy};

/// The fixed purge-by of role-class deltas: `admin` (each node keeps a replaced one
/// `ROLE_KEEP`, `role_kept`).
pub const ROLE_PURGE_BY: PurgeBy = PurgeBy::Admin;

/// The purge-by of every delta of an ephemeral commit: `writer` (spec/commits.md §2).
pub const EPHEMERAL_PURGE_BY: PurgeBy = PurgeBy::Writer;

/// The AK of the creation record.
pub const CREATED: &str = osis_schema::core_types::CREATED.as_str();

/// The AK of a thing's history setting (spec/history.md §3 The setting).
pub const RETENTION: &str = osis_schema::core_types::RETENTION.as_str();

/// The AK of the delta a purge request with nothing to reset carries.
pub const PURGE: &str = osis_schema::core_types::PURGE.as_str();

/// Whether a delta of `ak` is a destroying request's, what tells another node its thing was
/// destroyed (spec/history.md §11 Destruction): a purge's `purge.0`.
pub fn destroying_request(ak: &str) -> bool {
    ak == PURGE
}

/// Role-class aspects and `addenda.0`: fixed `ROLE_PURGE_BY`, each replaced delta kept
/// `ROLE_KEEP` after replaced.
pub fn role_kept(ak: &str) -> bool {
    is_role_class(ak) || is_addenda(ak)
}

/// Fixed purge-by of an AK, if it has one (role-class aspects, `addenda.0`, `purge.0`): no
/// setting governs it.
pub fn fixed_purge_by(ak: &str) -> Option<PurgeBy> {
    if destroying_request(ak) {
        // a commit carrying a request carries no `expires` from a setting
        Some(PurgeBy::AuthorOrAdmin)
    } else if role_kept(ak) {
        // an addendum is kept like a role commit: the judgment reads its delta, never a snapshot
        Some(ROLE_PURGE_BY)
    } else {
        None
    }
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
/// expiry above 0 and below forever, a `keep` with at least one bound, each within range
/// (`until` at most `FOREVER`, `after` below it).
pub fn entry_fits(e: &RetentionEntry) -> bool {
    let history = match e.history {
        Some(History::Keep { until, after }) => (until.is_some() || after.is_some()) && until.is_none_or(|t| t <= FOREVER) && after.is_none_or(|d| d < FOREVER),
        _ => true,
    };
    history && e.expires.is_none_or(|d| d > 0 && d < FOREVER)
}

/// Purge-by of a compaction-snapshot delta (spec/history.md §2): an aspect of fixed retention
/// keeps its fixed one; any other is `writer` (its history is the thing's setting).
pub fn snapshot_purge_by(ak: &str) -> PurgeBy {
    fixed_purge_by(ak).unwrap_or(PurgeBy::Writer)
}

/// Expiry of a write: an explicit T, else the schema's default duration from the write's `ts`.
/// Aspects with fixed retention never expire. A T above 2^63 - 1 is refused.
pub fn write_expires(ak: &str, ts: Ts, defaults: Option<&AspectDefaults>, set: Option<u64>) -> Result<Option<u64>, Error> {
    if fixed_purge_by(ak).is_some() {
        return Ok(None);
    }
    let t = match set {
        Some(t) => Some(t),
        None => defaults.and_then(|d| d.expires).map(|dur| ts.wall_ms().0.checked_add(dur).ok_or(Error::Build("expiry out of range"))).transpose()?,
    };
    if t.is_some_and(|t| t > FOREVER) {
        return Err(Error::Build("expiry out of range"));
    }
    // a `ts` ahead of the clock (a peer's fast clock read) has passed a short expiry: just after it
    Ok(t.map(|t| t.max(ts.wall_ms().0.saturating_add(1))))
}

/// Floor on keeping the blobs of a commit carrying a purge request: `wall_ms(ts) +
/// ROLE_KEEP`, whatever its deltas' bounds, ending at the commit's expiry.
pub fn purge_keep_until(h: &Header) -> Option<u64> {
    (!h.purge.is_empty()).then(|| h.ts.wall_ms().0.saturating_add(ROLE_KEEP_MS).min(h.expires.unwrap_or(u64::MAX)))
}

/// What a setting's entry says of an AK's replaced bodies (spec/history.md §3 The setting).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    /// No history promised.
    None,
    /// Kept `after` ms past replaced and/or until wall ms `until`, the later (a missing bound
    /// counts as 0; `until` `FOREVER`: for good).
    Keep { after: u64, until: u64 },
    /// Purge on replace.
    Purge,
}

impl Opt {
    /// What entry `e` says (none: no history promised).
    pub fn of(e: Option<&RetentionEntry>) -> Opt {
        match e.and_then(|e| e.history) {
            Some(History::Keep { until, after }) => Opt::Keep { after: after.unwrap_or(0), until: until.unwrap_or(0) },
            Some(History::PurgeOnReplace) => Opt::Purge,
            None => Opt::None,
        }
    }
}
