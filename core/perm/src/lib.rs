//! osis-perm: who may do what, as pure logic over what a node holds: whose each commit is (spec/actors.md), which grants and
//! revokes stand (spec/validity.md §1), and which content counts (§2). The node gives it plain facts (`Moves`) and asks
//! `Perm`. Layer 1 (notes/architecture.md). Design: notes/perm.md.
#![forbid(unsafe_code)]

mod actors;
mod auth;
mod content;
mod could;
mod count;
mod judge;
mod look;
mod parts;
mod perm;
mod types;
mod unit;
mod vouch;

pub use actors::{Actors, Gives, KeyFork, Keys, InnerAuthor, Moved, Rivals, Succession};
pub use auth::Auth;
pub use content::{Fact, FactClass, MemStore, Pair, Store};
pub use could::Lacks;
pub use count::{commits_walked, uncounted};
pub use judge::Verdict;
pub use look::{Side, Values};
pub use parts::Key;
pub use perm::{Changed, Forks, Kept, Moves, Perm};
pub use types::*;
pub use unit::Stand;
pub use vouch::Words;
