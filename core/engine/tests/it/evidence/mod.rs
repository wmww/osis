//! The evidence derivation (`osis_engine::per_unit::evidence`, notes/certificates.md;
//! spec/sync-judgement.md §2 Evidence of a unit): its work counted at n and 10n (`counts`), hand
//! histories through the reader's walk (`walk`) and the engine's (`engine`).

mod counts;
mod engine;
mod walk;
