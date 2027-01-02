//! osis-crdt: merge encodings: state, delta grammar, join, read, diff, paging (spec/crdt.md).
//! Defines `View`, `PageSink`, `PageSource`. Sequences in `seq`.
//! Layer 1 (notes/architecture.md). Notes: notes/crdt.md (Implementation).
#![forbid(unsafe_code)]

mod access;
mod delta;
mod before;
mod changes;
mod codec;
mod copies;
mod error;
mod fragment;
#[doc(hidden)]
pub mod fuzzing;
mod lifecycle;
mod linearize;
mod ops;
mod page;
mod page_join;
mod page_view;
mod paging;
mod recs;
mod page_index;
mod seq;
mod shape;
mod seq_diff;
mod seq_lin;
mod seq_ops;
mod seq_place;
mod seq_span;
mod seq_wire;
mod stamp;
mod stream;
mod supersede;
mod touch;
mod state;
mod undo;
mod view;
mod walk;
mod winners;
mod held;
mod row_pages;
mod wire;

// test support, also built for the fuzz targets (`--cfg fuzzing`, core/test/fuzz); test code
// for clippy's no-panic lints, which see only `cfg(test)`
#[cfg(any(test, fuzzing))]
#[cfg_attr(fuzzing, allow(dead_code))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod testutil;
// the `seq_ops` fuzz target's script and replay
#[cfg(fuzzing)]
#[allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod fuzz_seq;
#[cfg(test)]
mod tests_join;
#[cfg(test)]
mod tests_model;
#[cfg(test)]
mod tests_wire;
#[cfg(test)]
mod tests_ops;
#[cfg(test)]
mod tests_life;
#[cfg(test)]
mod tests_laws;
#[cfg(test)]
mod tests_review;
#[cfg(test)]
mod tests_seq;
#[cfg(test)]
mod tests_seq_ops;
#[cfg(test)]
mod tests_decoder;
#[cfg(test)]
mod tests_stream;
#[cfg(test)]
mod tests_walk;
#[cfg(test)]
mod tests_undo;
#[cfg(test)]
mod tests_winners;

pub use before::{BEFORE, Before};
pub use changes::Changes;
pub use winners::{Kind, Place, Winners, Won};
pub use held::{BUCKET, Body, BodyWrites, Corrupt, Held, MemRows, Row, Rows};
pub use row_pages::{PageCache, PagedRows};
pub use copies::CopyIndex;
pub use codec::{LinkTree, PageAt, TreePlace, decode_delta, decode_snapshot, encode_delta, encode_paged_snapshot, encode_snapshot, page_array, page_items, sources_of};
pub use error::Error;
pub use fragment::{BagKind, Bag, CaseWrite, Eid, Elem, Encoding, Entry, Key, Enum, Fragment, Map, Meta, RegWrite, Register, Set, Slots, Struct};
pub use delta::{DeltaBuilder, out_of_profile};
pub use touch::{moves, shapes, touches};
pub use access::value_at;
pub use ops::{Op, PathOp, PathSeg, Writer, create, diff, diff_values, remove, replace, reset_entries};
pub use undo::{Undone, restores, tells_before, undo};
pub use stream::{Checked, Head, Opened, Piece, Want, decode_checked, open_checked, stream_checked, stream_delta};
pub use lifecycle::sweep_paged;
pub use page_view::each_piece;
pub use page_join::Joined;
pub use page_index::{PageIndex, Wanted};
pub use page::{MemoryPages, PageError, PageParams, PageSink, PageSource, PageWalk, Paged, StoredPage, TestPages, Unpaged};
pub use paging::{Paths, Step};
pub use recs::{DotRange, Missed, asking, asking_of, of_loaded, unasked};
pub use state::SlotRef;
pub use seq::{Anchor, Seq, SeqContent, SeqElem};
pub use seq_diff::changes;
pub use seq_place::{PlaceBlock, PlaceDiff, PlaceRow, PlaceTop, PlacedElem, SeqPlace};
pub use stamp::{CounterRange, Dot, Interner, SESSION_LEN, SESSION_NONCE_LEN, Session, Source, SourceKind, Stamp};
pub use view::{AnyView, View};
pub use wire::{Dec, Delta, DeltaCtx, DeltaKind, Enc, Fact, Facts, Frontiers, fact_source, MAX_RUN, NONCE_LEN, Snapshot};
