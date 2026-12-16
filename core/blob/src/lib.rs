//! osis-blob: what every node knows of blobs and units, read or not: blob framing and
//! wraps, chunk trees and blob-backed pages, large values, stamps and deletes, addresses, links (spec/sync.md, spec/wire.md §5, §6, §8-§10, spec/crypto.md §4-§6). Pure
//! functions; randomness injected.
//! Layer 4 (notes/architecture.md). Notes: notes/sync-reasons.md (Wire); notes/data-model.md (Large values).
#![forbid(unsafe_code)]

pub mod addr;
pub mod auth;
pub mod blob;
mod cbor;
pub mod chunks;
mod error;
pub mod certificates;
pub mod link;
pub mod tree;
pub mod unit;

pub use addr::{Address, address_from_text, address_to_text};
pub use auth::{Along, DeleteItem, Stamp};
pub use blob::{Class, Prefix, SALT_END, blob_id, prefix_salt, check_size, frame, frame_under, open, clear_prefix, is_open_wrap, unwrap_any, wrap_order};
pub use chunks::{LargeParams, chunk_value, read_value, string_head};
pub use error::Error;
pub use certificates::Certificates;
pub use link::{DialHint, Link, Locator, ShareLink, link_peers, peers_from, peers_value};
pub use unit::{UNIT_LEN, UNIT_NAME_LEN, Unit, UnitKind, UnitName};
pub use tree::{BlobFetch, BlobReader, BlobSink, BlobStore, BlobWriter, Framing, Reuse, HashSink, LinkSource, MemoryBlobs, TreeReader, TreeSink, TreeWriter, read_tree, write_tree};
