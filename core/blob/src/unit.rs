//! Units (spec/sync.md §1, spec/wire.md §8 Unit): what nodes sync under one name, a thing and a
//! kind. A node keys a unit by its thing and kind; the wire names it by kind and address, which
//! only a node knowing the tid maps back.

use osis_base::Tid;
use osis_base::format::TID_LEN;

/// The length of `Unit::to_bytes`: how a node keys its own rows of a unit.
pub const UNIT_LEN: usize = TID_LEN + 1;

/// The length of a unit's name on the wire.
pub const UNIT_NAME_LEN: usize = 33;

/// A unit's name on the wire: its kind byte, then its thing's address.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitName(pub [u8; UNIT_NAME_LEN]);

/// Which unit of a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UnitKind {
    /// The thing's own entries: held by its readers and its stubs.
    Thing,
    /// The thing's readable closure as one bag: held by its blind stores.
    Kept,
    /// The thing's role log, where it is an actor (spec/sync-judgement.md §2 Logs): held by those that judge
    /// by it and do not hold the thing, and by those that do.
    Log,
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

    pub fn log(tid: Tid) -> Unit {
        Unit { tid, kind: UnitKind::Log }
    }

    pub fn is_kept(&self) -> bool {
        self.kind == UnitKind::Kept
    }

    fn kind_byte(&self) -> u8 {
        match self.kind {
            UnitKind::Thing => 0,
            UnitKind::Kept => 1,
            UnitKind::Log => 2,
        }
    }

    /// The bytes a node keys its rows of the unit by: its tid, then its kind byte (local).
    pub fn to_bytes(&self) -> [u8; UNIT_LEN] {
        let mut out = [0; UNIT_LEN];
        out[..TID_LEN].copy_from_slice(self.tid.as_bytes());
        out[TID_LEN] = self.kind_byte();
        out
    }

    /// `to_bytes` read back; `None` for any other bytes.
    pub fn from_bytes(b: &[u8]) -> Option<Unit> {
        let (t, k) = b.split_first_chunk::<TID_LEN>()?;
        let tid = Tid::from_bytes(*t);
        match k {
            [0] => Some(Unit::thing(tid)),
            [1] => Some(Unit::kept(tid)),
            [2] => Some(Unit::log(tid)),
            _ => None,
        }
    }

    /// Its name on the wire: kind byte (0 thing unit, 1 kept unit, 2 log unit), then `kdf("address", tid)`.
    pub fn name(&self) -> UnitName {
        let mut out = [0; UNIT_NAME_LEN];
        out[0] = self.kind_byte();
        out[1..].copy_from_slice(&osis_crypto::kdf::address(self.tid.as_bytes()));
        UnitName(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // a row's unit reads back from exactly its bytes
    #[test]
    fn row_bytes() {
        for u in [Unit::thing(Tid::from_bytes([1; 15])), Unit::kept(Tid::from_bytes([1; 15])), Unit::log(Tid::from_bytes([1; 15]))] {
            assert_eq!(Unit::from_bytes(&u.to_bytes()), Some(u));
        }
        for b in [vec![1; UNIT_LEN - 1], vec![0; UNIT_LEN + 1], vec![3; UNIT_LEN]] {
            assert_eq!(Unit::from_bytes(&b), None);
        }
    }
}
