//! osis-proto: the node-to-node protocol's bytes (spec/wire.md §2, §11-§12): its limits, frames,
//! Hello, every message, connection proofs and the relay gate;
//! no session. Layer 5 (notes/architecture.md). Notes: notes/sync-reasons.md (Wire).
#![forbid(unsafe_code)]

pub mod api;
mod dec;
mod error;
#[doc(hidden)]
pub mod examples;
pub mod frame;
pub mod hello;
pub mod limits;
pub mod msg;
pub mod prove;
pub mod relay;

pub use api::{ApiCode, Outcome, Payload};
pub use error::Error;
pub use frame::{FrameDecoder, encode_frame};
pub use hello::{ClockSamples, Hello, OFFSET_REPORT_MS, OffsetSample, PROTOCOL_VERSION, estimate_offset, negotiate};
pub use msg::{ChallengeSet, Code, Cursor, Event, Fetched, Flow, Id, Join, Msg, Named, Pull, PullReply, RecordAt, Rejected, SourceClass, Stream, UnitsKind, WantId, WantedItem};
pub use prove::{Proof, Prover};
pub use relay::{RelayGate, RelayLimits, RelaySource, RelayVerdict};
