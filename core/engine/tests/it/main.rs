//! osis-engine integration tests: one binary, one module per area (notes/testing.md, When tests run).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;
mod accounts;
mod pairing;
mod closure;
mod covered;
mod setting;
mod caches;
mod corrupt;
mod crash;
mod forks;
mod edits;
mod facade;
mod finalize;
mod encodings;
mod flows;
mod judgment;
mod keys;
mod key_grants;
mod listing;
mod order;
mod parts;
mod receive;
mod sessions;
mod review;
mod shred;
mod synthetic;
mod validity;
mod waits;
mod expiry_model;
mod write;
mod scale;
mod memory;
mod destruction;
mod refs;
mod role_paths;
mod own_things;
mod thing_cost;
mod copies;
mod resnapshot;
mod apply_order;
mod own_replaces;
mod outside;
mod carriers;
mod evidence;
mod proofs;
mod step_time;

/// Test binaries only (notes/architecture.md §5, `mimalloc`).
#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;
