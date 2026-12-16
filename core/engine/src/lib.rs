//! osis-engine: the node's engine. Engine (identity, clock, writing, reads), apply (receiving,
//! pending and parking, apply, validity and un-merge, receipts), retention (when
//! replaced, bounds, expiry, purge, snapshots), undo, engine events, `unit_tids`, `flows` and `rotation`
//! (role changes), `local_peer` (engines exchanging commits directly), `sync` (the facade sync
//! reads the engine through). Sync runs above it.
//! Modules: notes/engine.md. Layer 7 (notes/architecture.md).
#![forbid(unsafe_code)]

pub mod apply;
pub mod closure;
pub mod engine;
pub mod ephemeral;
pub mod error;
pub mod events;
pub mod flows;
pub mod identity;
pub mod per_unit;
pub mod local_peer;
pub mod retention;
pub mod rotation;
pub mod sides;
pub mod sync;
pub mod undo;
pub(crate) mod waits;

pub use apply::{Creation, Ingested, Reason};
pub use apply::carriers::Carrier;
pub use apply::walks::Wants;
pub use apply::receipt::LoweringScope;
pub use engine::{Config, Engine, MintAdmin, Mutation};
pub use engine::view::View;
/// A lowering's frontier, as `Mutation::frontier` takes it.
pub use osis_perm::Frontier;
pub use error::{Error, Result};
pub use ephemeral::Written;
pub use events::{Cause, Event, CommitChange, Origin};
pub use events::notices::Note;
pub use identity::Identity;
pub use sides::{ForkInfo, Side};
pub use closure::strongs_in;

#[cfg(test)]
/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
