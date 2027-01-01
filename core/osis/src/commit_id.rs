//! `CommitId` and `Place`: opaque names an app keeps, compares and passes back. What they hold
//! (a commit's hash, a hybrid clock value) stays inside.

use crate::error::{Error, Result};
use osis_base::hex;
use osis_base::{CommitId as RawCommitId, Ts, Time};
use osis_engine::engine::listing as engine;

/// Names one commit: what `Write::commit` gives, and what `Write::revert`, `Scope::Commit` and `Purge::Commit` take. Its text form (`Display`, `FromStr`) keeps it anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CommitId(pub(crate) RawCommitId);

#[doc(hidden)]
impl From<RawCommitId> for CommitId {
    fn from(c: RawCommitId) -> CommitId {
        CommitId(c)
    }
}

impl std::fmt::Display for CommitId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&hex::encode(&self.0.0))
    }
}

impl std::str::FromStr for CommitId {
    type Err = Error;
    fn from_str(s: &str) -> Result<CommitId> {
        let bad = || Error::Invalid(format!("not a commit id: {s:?}"));
        let c = hex::decode(s).and_then(|b| <[u8; 32]>::try_from(b).ok()).ok_or_else(bad)?;
        Ok(CommitId(RawCommitId(c)))
    }
}

/// A place among commits, for `Start::Before` and `After`: a commit's (`Commit::place`) or a time's (`Place::at`).
/// Places order as history does, and so do their texts (`Display`, `FromStr`), which keep one anywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Place(pub(crate) engine::CommitPos);

impl Place {
    /// The place before everything written at `time` or later.
    pub fn at(time: Time) -> Place {
        Place(engine::CommitPos::time(ts_at(time)))
    }

    pub(crate) fn of(ts: Ts, id: CommitId) -> Place {
        Place(engine::CommitPos { ts, id: id.0 })
    }
}

/// The first hybrid time at `t`; past the last one it can name, the last.
fn ts_at(t: Time) -> Ts {
    Ts::make(t, 0).unwrap_or_else(|| Ts::make(Time(Ts::WALL_LIMIT - 1), 0xffff).unwrap_or_default())
}

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the time padded: texts sort as places do
        write!(f, "{:020}/{}", self.0.ts.to_u64(), CommitId(self.0.id))
    }
}

impl std::str::FromStr for Place {
    type Err = Error;
    fn from_str(s: &str) -> Result<Place> {
        let bad = || Error::Invalid(format!("not a commit's place: {s:?}"));
        let (ts, id) = s.split_once('/').ok_or_else(bad)?;
        let ts = ts.parse().ok().and_then(Ts::from_u64).ok_or_else(bad)?;
        Ok(Place::of(ts, id.parse()?))
    }
}

/// Where a page of history starts, and which way it goes: `Newest` and `Before` towards older commits, `Oldest` and `After`
/// towards newer ones. A place named is not on the page itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// The newest commit, going older.
    Newest,
    /// The oldest commit, going newer.
    Oldest,
    /// Before this place, going older.
    Before(Place),
    /// After this place, going newer.
    After(Place),
}

impl Start {
    /// Whether it goes towards newer commits.
    pub(crate) fn newer(&self) -> bool {
        matches!(self, Start::Oldest | Start::After(_))
    }
}

#[doc(hidden)]
impl From<Start> for engine::CommitFrom {
    fn from(f: Start) -> engine::CommitFrom {
        match f {
            Start::Newest => engine::CommitFrom::Newest,
            Start::Oldest => engine::CommitFrom::Oldest,
            Start::Before(p) => engine::CommitFrom::Before(p.0),
            Start::After(p) => engine::CommitFrom::After(p.0),
        }
    }
}
