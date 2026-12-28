//! osis-engine integration tests: one binary (notes/testing.md, When tests run).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod actors;
mod common;
// (not on actors yet) mod compaction;
// (not on actors yet) mod counts;
// (not on actors yet) mod covered;
// (not on actors yet) mod faults;
// (not on actors yet) mod history;
// (not on actors yet) mod keys;
// (not on actors yet) mod pages;
// (not on actors yet) mod refusals;
// (not on actors yet) mod values;
// (not on actors yet) mod waits;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
