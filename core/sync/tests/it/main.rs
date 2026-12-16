//! osis-sync's one test binary: the harness (notes/sync-test-harness.md) and every sync test on it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

//~mod reference;
//~mod forks;
//~mod faults;
//~mod flows;
//~mod growth;
//~mod idle;
//~mod memory;
//~mod first;
//~mod harness;
//~mod holding;
//~mod keep;
//~mod leave;
//~mod links;
//~mod grants;
mod joint;
mod session;
//~mod silent;
//~mod read;
//~mod removal_cost;
//~mod retention;
//~mod status;
mod store;
mod opens;
//~mod pieces;
//~mod public;
mod streams;
//~mod world;
//~mod deletes;
//~mod writer_deletes;
//~mod again;
//~mod bare;
//~mod destruction;
//~mod driver;
//~mod duties;
//~mod ephemeral;
//~mod reach;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
