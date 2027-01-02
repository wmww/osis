//! osis-blob: what every node knows of blobs and units, read or not: blob framing and
//! wraps, chunk trees and blob-backed pages, large values, stamps and deletes, addresses, links (spec/sync.md, spec/wire.md
//! §5, §6, §8-§10, spec/crypto.md §4-§6). Pure functions; randomness injected.
//! Layer 4 (notes/architecture.md). Notes: notes/sync-reasons.md (Wire); notes/data-model.md (Large values).
#![forbid(unsafe_code)]

pub mod addr;
pub mod auth;
pub mod blob;
mod cbor;
pub mod chunks;
pub mod certificates;
pub mod link;
pub mod tree;
pub mod unit;

pub use addr::{Address, address_from_text, address_to_text};
pub use auth::{DeleteItem, Stamp};
pub use blob::{Class, Prefix, SALT_END, blob_id, prefix_salt, frame, frame_under, open, Wrap, unwrap_any};
pub use chunks::{LargeParams, chunk_value, read_value, string_head};
/// One error with osis-commit's, whose chunk trees this crate's blobs carry (notes/architecture.md §3).
pub use osis_commit::Error;
pub use certificates::Certificates;
pub use link::{DialHint, Link, Locator, ShareLink, link_peers};
pub use unit::{UNIT_LEN, UNIT_NAME_LEN, Unit, UnitName};
pub use tree::{BlobFetch, BlobReader, BlobSink, BlobStore, BlobWriter, Framing, Reuse, HashSink, LinkSource, MemoryBlobs, TreeReader, TreeSink, TreeWriter, read_tree, write_tree};
