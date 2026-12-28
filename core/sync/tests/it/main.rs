//! osis-sync's one test binary: the harness (notes/sync-test-harness.md) and every sync test on it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

// (not on actors yet) mod forks;
// (not on actors yet) mod flows;
// (not on actors yet) mod growth;
// (not on actors yet) mod idle;
// (not on actors yet) mod memory;
// (not on actors yet) mod first;
mod harness;
mod stories;
// (not on actors yet) mod holding;
// (not on actors yet) mod hostile;
// (not on actors yet) mod keep;
// (not on actors yet) mod leave;
// (not on actors yet) mod links;
// (not on actors yet) mod grants;
// (not on actors yet) mod served;
// (not on actors yet) mod session;
// (not on actors yet) mod silent;
// (not on actors yet) mod read;
// (not on actors yet) mod rest;
// (not on actors yet) mod retention;
// (not on actors yet) mod rotation;
// (not on actors yet) mod status;
// (not on actors yet) mod store;
// (not on actors yet) mod opens;
// (not on actors yet) mod permissions;
// (not on actors yet) mod pieces;
// (not on actors yet) mod public;
// (not on actors yet) mod streams;
// (not on actors yet) mod writes;
// (not on actors yet) mod deletes;
// (not on actors yet) mod writer_deletes;
// (not on actors yet) mod again;
// (not on actors yet) mod bare;
// (not on actors yet) mod bent;
// (not on actors yet) mod destruction;
// (not on actors yet) mod driver;
// (not on actors yet) mod ears;
// (not on actors yet) mod ephemeral;
// (not on actors yet) mod reach;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
