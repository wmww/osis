//! osis-keys: who can open a thing's read key, as pure rules over what a node holds of key records
//! (spec/keys.md). `held` is that: current keys, tips, leading back. `judge` compares a key's boxes
//! with what the roster asks: what to add, and when to rotate. `parts` is what a role commit writes of
//! it and what makes that bad input. `ring` opens keys; `make` writes rotations, boxes and history.
//! Layer 3 (notes/architecture.md).
#![forbid(unsafe_code)]

mod held;
mod judge;
mod make;
mod parts;
mod ring;
#[cfg(test)]
mod tests;

pub use held::{Record, ThingKeys, World, leads_back, unspent};
pub use judge::{Me, Plan, Roster, Seal, Sealing, Why, due, missing, plan, seal_at};
pub use make::{Made, Maker, Rotation, granted};
pub use parts::{Error, derived_id, key_id, needs_write, rest, well_formed};
pub use ring::Ring;

/// The roster a history entry's floor is judged by, by actor: every reading actor of a thing with its
/// floor (spec/keys.md §4, §8).
pub type Readers = std::collections::BTreeMap<osis_base::Actor, u64>;
