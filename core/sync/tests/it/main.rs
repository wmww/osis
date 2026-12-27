//! osis-sync's one test binary: the harness (notes/sync-test-harness.md) and every sync test on it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod forks;
mod faults;
mod flows;
mod growth;
mod idle;
mod memory;
mod first;
mod harness;
mod holding;
mod hostile;
mod keep;
mod leave;
mod links;
mod grants;
mod served;
mod session;
mod share;
mod silent;
mod read;
mod rest;
mod retention;
mod rotation;
mod status;
mod store;
mod opens;
mod permissions;
mod pieces;
mod public;
mod streams;
mod world;
mod writes;
mod deletes;
mod writer_deletes;
mod again;
mod bare;
mod bent;
mod destruction;
mod driver;
mod ears;
mod ephemeral;
mod reach;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
