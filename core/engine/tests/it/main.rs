//! osis-engine integration tests: one binary (notes/testing.md, When tests run).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
mod compaction;
mod counts;
mod covered;
mod faults;
mod history;
mod keys;
mod pages;
mod refusals;
mod values;
mod waits;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
