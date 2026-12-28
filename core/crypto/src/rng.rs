//! Deterministic CSPRNG for tests, vectors and the simulator: the BLAKE3 XOF keyed by a seed.
//! Libraries never own randomness (notes/architecture.md §2); drivers pass `OsRng`.

use rand_core::{TryCryptoRng, TryRng, UnwrapErr};
use std::convert::Infallible;

/// BLAKE3 XOF stream keyed by a 32-byte seed. A secure stream, but its seed is the whole secret:
/// production code uses the OS generator.
pub struct SeededRng(blake3::OutputReader);

/// A node's generator: a secure one, which a test's world copy can copy (`test_copy`).
pub trait NodeRng: rand_core::CryptoRng + Send {
    /// Tests only (world copies, notes/test-harnesses.md): a generator continuing as this one would,
    /// the same stream for a seeded one. Never in a product: two nodes drawing one stream draw
    /// the same nonces and keys.
    #[doc(hidden)]
    fn test_copy(&self) -> Box<dyn NodeRng>;
}

impl NodeRng for SeededRng {
    fn test_copy(&self) -> Box<dyn NodeRng> {
        Box::new(SeededRng::test_copy(self))
    }
}

impl NodeRng for OsRng {
    fn test_copy(&self) -> Box<dyn NodeRng> {
        Box::new(OsRng)
    }
}

/// The operating system's generator. Panics when the system gives no randomness: nothing safe can be
/// done without.
#[derive(Clone, Copy, Debug, Default)]
pub struct OsRng;

impl TryRng for OsRng {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        UnwrapErr(getrandom::SysRng).try_next_u32()
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        UnwrapErr(getrandom::SysRng).try_next_u64()
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Infallible> {
        UnwrapErr(getrandom::SysRng).try_fill_bytes(dest)
    }
}

impl TryCryptoRng for OsRng {}

impl SeededRng {
    /// Tests only: `NodeRng::test_copy` by value.
    #[doc(hidden)]
    pub fn test_copy(&self) -> SeededRng {
        SeededRng(self.0.clone())
    }

    pub fn from_seed(seed: [u8; 32]) -> SeededRng {
        SeededRng(blake3::Hasher::new_keyed(&seed).finalize_xof())
    }
    /// Seed from a number (simulator and test seeds).
    pub fn from_u64(n: u64) -> SeededRng {
        let mut seed = [0u8; 32];
        if let Some(head) = seed.get_mut(..8) {
            head.copy_from_slice(&n.to_le_bytes());
        }
        SeededRng::from_seed(seed)
    }
}

impl TryRng for SeededRng {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        let mut b = [0u8; 4];
        self.0.fill(&mut b);
        Ok(u32::from_le_bytes(b))
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        let mut b = [0u8; 8];
        self.0.fill(&mut b);
        Ok(u64::from_le_bytes(b))
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Infallible> {
        self.0.fill(dest);
        Ok(())
    }
}

impl TryCryptoRng for SeededRng {}

impl Drop for SeededRng {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_core::Rng;

    // notes/test-harnesses.md, Copied worlds: a copy goes on with the same stream,
    // the original unmoved
    #[test]
    fn a_copy_goes_on_with_the_same_stream() {
        let mut a = SeededRng::from_u64(7);
        let same = a.test_copy().next_u64();
        assert_eq!(a.next_u64(), same);
    }
}
