//! osis-keys: who can open a thing's read key, as pure rules over what a node holds of key records
//! (spec/keys.md). `basis` says which records count in a
//! reading; `actors` how the keys of the actors it is sealed to stand, and `held` is the rest: current keys, tips. `judge` compares a key's seals
//! with what the grants ask: what to add, and when to rotate. `parts` is what a role commit writes of
//! it and what makes that bad input. `ring` opens keys; `make` writes rotations, seals and history.
//! `seeds` does for an actor's own keys, whose seeds stand on the thing behind it, what `judge` and `make` do for a thing's.
//! Layer 3 (notes/architecture.md).
#![forbid(unsafe_code)]

mod actors;
mod basis;
mod held;
mod judge;
mod make;
mod parts;
mod ring;
mod seeds;
#[cfg(test)]
mod tests;

pub use actors::{ActorView, Actors, SetStands, LEVELS, Stands};
pub use basis::{Counts, RoleLog, may_carry};
pub use held::{Record, Said, SealOf, SealedTo, ThingKeys};
pub use judge::{Grants, Plan, Seal, Sealing, Why, due, granted, missing, plan, seal_at};
pub use make::{Earlier, KeyWriter, Made, hide};
pub use parts::{Error, derived_id, key_id, needs_write, rest, well_formed};
pub use ring::{Found, Ring};
pub use seeds::{Behind, End, SetAuthor, Replacing, Succeed, hands_over, successions, SealsOf, SeedSeals, SeedTo, SeedWhy, actors_named, take_seeds};

/// The grants a history entry's floor is judged by, by actor: every reading actor of a thing with its
/// floor (spec/keys.md §4, §8).
pub type Readers = std::collections::BTreeMap<osis_base::ActorId, u64>;
