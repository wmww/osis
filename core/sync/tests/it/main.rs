//! osis-sync's one test binary: the harness (notes/sync-test-harness.md) and every sync test on it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod carriage;
mod differential;
mod faults;
mod flows;
mod growth;
mod idle;
mod memory;
mod first;
mod harness;
mod holding;
mod deposits;
mod keep;
mod leave;
mod links;
mod grants;
mod session;
mod sims;
mod read;
mod removal_cost;
mod retention;
mod status;
mod store;
mod opens;
mod pieces;
mod public;
mod streams;
mod stubs;
mod world;
mod deletes;
mod delete_keys;
mod again;
mod bare;
mod destruction;
mod driver;
mod duties;
