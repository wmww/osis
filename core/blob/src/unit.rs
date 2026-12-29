//! Units (spec/sync.md §1, spec/wire.md §8 Unit): what nodes sync under one name. A node keys a unit by the thing or
//! actor it is of and its kind; the wire names it by kind and address, which only a node knowing whose it is maps back.

use osis_base::format::TID_LEN;
use osis_base::{ACTOR_ID_LEN, ActorId, Tid};

/// The length of `Unit::to_bytes`: how a node keys its own rows of a unit.
pub const UNIT_LEN: usize = ACTOR_ID_LEN + 1;

/// The length of a unit's name on the wire.
pub const UNIT_NAME_LEN: usize = 33;

/// A unit's name on the wire: its kind byte, then the address of what it is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UnitName(pub [u8; UNIT_NAME_LEN]);

/// A unit as a node knows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Unit {
    /// A thing's own entries: held by its readers.
    Thing(Tid),
    /// A thing's readable closure as one bag: held by its blind stores.
    Kept(Tid),
    /// An actor's key unit: its record and successions, open to whoever knows the actor (spec/actors.md §1).
    Keys(ActorId),
}

impl Unit {
    /// The thing it is of; none for a key unit.
    pub fn tid(&self) -> Option<Tid> {
        match self {
            Unit::Thing(t) | Unit::Kept(t) => Some(*t),
            Unit::Keys(_) => None,
        }
    }

    /// The actor whose key unit it is.
    pub fn actor(&self) -> Option<ActorId> {
        match self {
            Unit::Keys(a) => Some(*a),
            Unit::Thing(_) | Unit::Kept(_) => None,
        }
    }

    pub fn is_kept(&self) -> bool {
        matches!(self, Unit::Kept(_))
    }

    /// Its kind byte, and the ID of what it is of.
    fn parts(&self) -> (u8, &[u8]) {
        match self {
            Unit::Thing(t) => (0, t.as_bytes()),
            Unit::Kept(t) => (1, t.as_bytes()),
            Unit::Keys(a) => (2, a.as_bytes()),
        }
    }

    /// The bytes a node keys its rows of the unit by: the ID, zeros up to an actor's length, then the kind byte (local).
    pub fn to_bytes(&self) -> [u8; UNIT_LEN] {
        let (kind, id) = self.parts();
        let mut out = [0; UNIT_LEN];
        out.iter_mut().zip(id).for_each(|(o, b)| *o = *b);
        out[ACTOR_ID_LEN] = kind;
        out
    }

    /// `to_bytes` read back; `None` for any other bytes.
    pub fn from_bytes(b: &[u8]) -> Option<Unit> {
        let (id, k) = b.split_first_chunk::<ACTOR_ID_LEN>()?;
        let tid = || id.split_first_chunk::<TID_LEN>().filter(|(_, z)| z.iter().all(|b| *b == 0)).map(|(t, _)| Tid::from_bytes(*t));
        match k {
            [0] => tid().map(Unit::Thing),
            [1] => tid().map(Unit::Kept),
            [2] => Some(Unit::Keys(ActorId::from_bytes(*id))),
            _ => None,
        }
    }

    /// Its name on the wire: kind byte (0 thing unit, 1 kept unit, 2 key unit), then the address.
    pub fn name(&self) -> UnitName {
        let (kind, id) = self.parts();
        let mut out = [0; UNIT_NAME_LEN];
        out[0] = kind;
        out[1..].copy_from_slice(&osis_crypto::kdf::address(id));
        UnitName(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // a row's unit reads back from exactly its bytes
    #[test]
    fn row_bytes() {
        for u in [Unit::Thing(Tid::from_bytes([1; 24])), Unit::Kept(Tid::from_bytes([1; 24])), Unit::Keys(ActorId::from_bytes([1; 32]))] {
            assert_eq!(Unit::from_bytes(&u.to_bytes()), Some(u));
        }
        for b in [vec![1; UNIT_LEN - 1], vec![0; UNIT_LEN + 1], vec![3; UNIT_LEN], [vec![1; UNIT_LEN - 1], vec![0]].concat()] {
            assert_eq!(Unit::from_bytes(&b), None);
        }
    }
}
