//! osis-base: values and their canonical CBOR, tids, references, ids, format constants, chunker, hashing, hex,
//! base64url, `Clock`, `impl_error!`, `memo` (stamps and memos), `costs` (spec/data-model.md, spec/versioning.md §1). Synchronous, no I/O.
//! Layer 0 (notes/architecture.md). Surface: notes/data-model.md.
#![forbid(unsafe_code)]

mod actors;
pub mod base64url;
pub mod cbor;
pub mod chunker;
// phase timers and work counts for scale tests (always compiled)
pub mod costs;
#[doc(hidden)]
pub mod copying;
mod error;
// a debug-build round bound on fixpoint loops (a hang panics with its cause)
pub mod loop_guard;
pub mod flat;
pub mod format;
pub mod hash;
pub mod hex;
// derived values that depend on exactly what they read (engine, node-sync, the store's stamps)
pub mod memo;
// persistent ordered maps and sets (the engine's index state)
// test support (panics on bad test settings; only tests call it)
#[doc(hidden)]
#[allow(clippy::panic, clippy::expect_used)]
pub mod testenv;
// debug builds: a per-thread line sink harness traces print (`OSIS_SYNC_TRACE`)
#[cfg(debug_assertions)]
#[doc(hidden)]
pub mod trace;
mod ids;
mod refs;
mod time;
mod sorted;
mod value;

pub use cbor::{CanonicalBytes, DecodeError, Limits, Place, Reader, decode, decode_charged, decode_prefix, encode, item_prefix, visit_items, visit_link_sites, visit_links, LinkSite};
pub use chunker::{ChunkParams, Chunker, PageCutter};
pub use error::{Classified, ErrorClass};
pub use actors::{ACTOR_ID_LEN, ActorId, ActorIdParseError, ActingKey, ActorKind, ActorRecord, Gives, KEM_KEY_LEN, ActingKeySet, SIGN_KEY_LEN, SignedBy, SuccessionId};
pub use ids::{PEER_SCHEME, peer_url, Address, Ak, AkError, BlobId, CommitId, CreationRecord, ActingKeyId, KeyId, Tid, Link, Markers, PurgeBy, Role, TidParseError};
pub use refs::{Ref, RefKind, Strong, Weak};
pub use time::{Clock, ManualClock, Mono, SystemClock, Time, Ts};
pub use sorted::{ValueMap, ValueSet};
pub use value::{Float, Unknown, Value};
