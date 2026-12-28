//! The reference model of who may do what, independent of any osis crate and written from spec/actors.md,
//! spec/validity.md and spec/permissions.md: the oracle for osis-perm, never patched to match it (README.md).

pub mod case;
pub mod model;
pub mod worlds;

/// Roles, `None` below sync.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum Role {
    None,
    Sync,
    Read,
    Write,
    Admin,
}

/// Seeded xorshift generator: every history is a seed (0 included).
pub struct Rng(pub u64);
impl Rng {
    /// Generator `th` (a thread's, or a world's: `each_world`) of a search seeded `seed`.
    pub fn thread(seed: u64, th: usize) -> Rng {
        Rng(seed ^ (th as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }
    pub fn next(&mut self) -> u64 {
        // (xorshift never leaves a zero state, nor reaches one)
        if self.0 == 0 {
            self.0 = 0x9E37_79B9_7F4A_7C15;
        }
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn perm(&mut self, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).collect();
        for i in (1..n).rev() {
            v.swap(i, self.below(i + 1));
        }
        v
    }
}
