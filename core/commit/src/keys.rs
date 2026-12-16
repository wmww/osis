//! The clear prefix inputs of a linked blob (spec/wire.md §5).

/// Clear blob prefix inputs of a linked blob (spec/wire.md §5): its salt and expiry; osis-blob
/// lays the prefix out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    pub salt: [u8; 16],
    /// Expiry `T`, wall ms.
    pub expiry: Option<u64>,
}
