//! The rules of issues/design-pass.md, as code that stays close to their words. README.md says which is where, and what each is for.
//! - `world`: commits and successions, what they name, and the lines of an actor's keys.
//! - `read`: what a node makes of one thing, from the commits it holds and its sides alone.
//! - `node`: what a node holds, which sides it comes to, and what it shows.
//! - `writer`: what an honest node writes, asked and unasked.
//! - `data`: a thing's data keys, as far as forks touch them; and what a blind store serves.
//! - `check`: what must hold after every step.
pub mod check;
pub mod data;
pub mod node;
pub mod read;
pub mod world;
pub mod writer;
pub use node::*;
pub use read::*;
pub use roles_model::{Rng, Role};
pub use world::*;
pub use writer::*;
