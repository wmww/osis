//! Brute-force reference model of what a node holding a set of commits reads and keeps: apply
//! and waits, validity along stated paths (judged by roles-model `paths`), undo, purge, expiry and the thing's
//! history setting (spec/commits.md §4, spec/history.md §1-§14, spec/crdt.md §4.6-§4.8,
//! spec/permissions.md §5, spec/history.md §2). Slow and small on purpose; every query recomputes from scratch.
//! Values are crdt-model fragments: crdt-model is the one model of values (join, prune, read,
//! un-merge, strip, death, covering). README.md: input format; AMBIGUITIES.md: the choices the spec left; ASSUMPTIONS.md: what is cut.
pub mod addresses;
pub mod strong_tree;
pub mod connlived;
pub mod copy_cut;
pub mod edits;
pub mod evidence;
pub mod fetch;
pub mod freed;
pub mod gen;
pub mod model;
pub mod overlap;
pub mod reconcile;
pub mod roles;
pub mod strip;
pub mod thing_history;
pub mod types;
pub mod undo;

pub use model::{act, at_quiet, cover, creation, owed_covers, evaluate, evaluate_with, join, judged, judged_with, promotes, kept_until, snapshot_state, timeline, Dots, DropWhy, Fate, KeepWhy, LeftoverWhy, Outcome, PartRef};
pub use types::*;
