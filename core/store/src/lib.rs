//! osis-store: encrypted local store (notes/local-store.md): `Backend` (opaque transactional KV
//! plus blob area; `MemoryBackend`, `RedbBackend` over redb) and `Store` (encrypted units on a
//! key tree rooted in erasable `RootStorage`). Layer 5 (notes/architecture.md).
#![forbid(unsafe_code)]

// from the bottom up
mod backend;
mod memory;
mod file;
mod root;
mod rows;
mod dirty;
mod pager;
mod btree;
mod overlay;
mod stamps;
mod store;
mod record;
mod nodelog;
mod changed;
mod cipher;
mod codec;
mod error;
mod forensic;

pub use backend::{Backend, BackendError, BackendView, KeyValue, Op, WriteBatch, prefix_end, restrict_to_owner};
pub use file::RedbBackend;
pub use codec::{R, W};
pub use cipher::{BlobArea, BlobView, CipherStore, CipherTx, Ciphertext, test_copy_shared};
pub use error::Error;
pub use nodelog::{CURSOR_LEN, INCARNATIONS_KEPT, LogRead, LoggedEvent, NodeEvent};
pub use memory::{Fault, Faults, Io, MemoryBackend, Synced};
pub use forensic::{Ciphers, Evidence, Recovered, Source, attack};
pub use pager::StoreConfig;
pub use record::{RECORD_BUDGET, Record, RecordId, RecordRow};
pub use root::{FileRoot, MemoryRoot, RootRecord, RootStorage, sync_parent};
pub use store::{AspectUnit, Pending, PendingKind, Reads, Shred, Store, StoreView, Suspended, Table, Transaction, bytes_handed};
