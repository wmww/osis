//! What a writer supplies, and the clear prefix inputs of a linked blob (spec/wire.md §5).

use crate::header::WriteEpoch;
use osis_base::Tid;
use osis_crypto::Secret32;

/// What a writer supplies (osis-keys and the node implement it).
pub trait Secrets {
    /// Dedup secret of a thing (spec/crypto.md §3).
    fn dedup(&self, tid: &Tid) -> Option<Secret32>;
    /// The epoch a content commit writes a thing's parts under (spec/wire.md §4 `WriteEpoch`):
    /// the one the writer's encryptions of them seal under.
    fn write_epoch(&self, tid: &Tid) -> Option<WriteEpoch>;
    /// The sync epoch a role commit writing a thing's `keys.0` or `secrets.0` seals its
    /// role-class parts there under, at every node (spec/crypto.md §4 Who wraps under what),
    /// named in the thing's group.
    fn role_epoch(&self, tid: &Tid) -> Option<WriteEpoch>;
}

/// Clear blob prefix inputs of a linked blob (spec/wire.md §5): its salt and expiry; osis-blob
/// lays the prefix out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    pub salt: [u8; 16],
    /// Expiry `T`, wall ms.
    pub expiry: Option<u64>,
}
