//! Units and their IDs (spec/sync.md §1, spec/wire.md §8 Unit ID). A node keys a unit it syncs
//! by its thing and kind; the wire names it by its ID alone, which only a node knowing the tid
//! maps back.

use osis_base::Tid;

/// A unit's ID on the wire: 32 bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitId(pub [u8; 32]);

/// Which unit of a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitKind {
    /// The thing's own entries, under its address; held by its readers and stubs.
    Thing,
    /// The thing's readable closure as one bag; held by its keepers and the readers serving them.
    Kept,
}

/// A unit as a node knows it: its thing and kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Unit {
    pub tid: Tid,
    pub kind: UnitKind,
}

impl Unit {
    pub fn thing(tid: Tid) -> Unit {
        Unit { tid, kind: UnitKind::Thing }
    }

    pub fn kept(tid: Tid) -> Unit {
        Unit { tid, kind: UnitKind::Kept }
    }

    pub fn is_kept(&self) -> bool {
        self.kind == UnitKind::Kept
    }

    /// `kdf("address", tid)` for a thing unit, `kdf("kept", tid)` for a kept unit.
    pub fn id(&self) -> UnitId {
        UnitId(osis_crypto::kdf::unit_id(self.is_kept(), self.tid.as_bytes()))
    }
}
