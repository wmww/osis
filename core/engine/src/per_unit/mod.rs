//! Units (spec/sync-judgement.md §1): which blobs go under which unit (closure,
//! entitlement), sections per thing, wraps, stamps and deposits, the keys a peer's head
//! calls for, certificate blobs. Synchronous functions over the `Engine`.

pub(crate) mod heads;
mod blobs;
pub(crate) use blobs::{RoleKeyEpochs, encrypt_blocked_in};
mod certs;
pub(crate) mod claims;
pub(crate) use certs::{Excerpt, judged_valid};
pub(crate) mod opened;
pub(crate) mod unread;

pub use blobs::{Body, Cert, CertEpochs, HeadKeys, OpenedBlob, Sealed, fetch_order, frame_envelope};
pub use blobs::BodyCtx;
#[cfg(test)]
pub(crate) use blobs::READABLE_EXCERPTS_OFF;
pub use certs::{Certs, Parts, Walk};
