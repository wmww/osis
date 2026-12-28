//! osis-sync's one test binary: the harness (notes/sync-test-harness.md) and every sync test on it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

// (not on actors yet) mod forks;
mod flows;
// (not on actors yet) mod growth;
mod idle;
mod memory;
mod first;
mod harness;
mod stories;
// (not on actors yet) mod holding;
mod hostile;
mod keep;
// (not on actors yet) mod leave;
// (not on actors yet) mod links;
// (not on actors yet) mod grants;
mod served;
mod session;
mod silent;
mod read;
mod rest;
mod retention;
mod rotation;
mod status;
mod store;
mod opens;
// (not on actors yet) mod permissions;
mod pieces;
mod public;
mod streams;
mod writes;
mod deletes;
mod writer_deletes;
mod again;
mod bare;
// (not on actors yet) mod bent;
mod destruction;
mod driver;
// (not on actors yet) mod ears;
mod ephemeral;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
