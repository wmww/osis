//! Units and their IDs (spec/sync.md §1, spec/wire.md §8 Unit ID). A node keys a unit it syncs
//! by its thing and kind; the wire names it by its ID alone, which only a node knowing the tid
//! maps back.

use osis_base::Tid;
use osis_base::format::TID_LEN;

/// The length of `Unit::to_bytes`.
pub const UNIT_LEN: usize = TID_LEN + 1;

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

    /// The bytes a node keys its rows of the unit by: its tid, then 0 for a thing unit, 1 for a
    /// kept unit (local, never on the wire).
    pub fn to_bytes(&self) -> [u8; UNIT_LEN] {
        let mut out = [0; UNIT_LEN];
        out[..TID_LEN].copy_from_slice(self.tid.as_bytes());
        out[TID_LEN] = u8::from(self.is_kept());
        out
    }

    /// `to_bytes` read back; `None` for any other bytes.
    pub fn from_bytes(b: &[u8]) -> Option<Unit> {
        let (t, k) = (b.get(..TID_LEN)?, *b.get(TID_LEN)?);
        if b.len() != UNIT_LEN || k > 1 {
            return None;
        }
        let tid = Tid::from_bytes(t.try_into().ok()?);
        Some(Unit { tid, kind: if k == 1 { UnitKind::Kept } else { UnitKind::Thing } })
    }

    /// `kdf("address", tid)` for a thing unit, `kdf("kept", tid)` for a kept unit.
    pub fn id(&self) -> UnitId {
        UnitId(osis_crypto::kdf::unit_id(self.is_kept(), self.tid.as_bytes()))
    }
}
