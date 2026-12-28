//! Tests: NIST's ACVP vectors for ML-DSA-65 and ML-KEM-768, a few of each kind in
//! tests/data/acvp.txt, or every one from `OSIS_ACVP_FILE` (tests/data/acvp.py makes both).

use rand_core::{TryCryptoRng, TryRng};
use std::convert::Infallible;

/// Gives `f` the fields of each case of `kind`; how many there were.
pub fn cases<const N: usize>(kind: &str, mut f: impl FnMut([Vec<u8>; N])) -> usize {
    let all = std::env::var_os("OSIS_ACVP_FILE").map(|p| std::fs::read_to_string(p).unwrap());
    let text = all.as_deref().unwrap_or(include_str!("../tests/data/acvp.txt"));
    let lines = text.lines().filter_map(|l| l.strip_prefix(kind)?.strip_prefix(' '));
    lines.map(|l| f(l.split(' ').map(|x| osis_base::hex::decode(x.trim_matches('-')).unwrap()).collect::<Vec<_>>().try_into().unwrap())).count()
}

/// A generator giving these bytes and no more.
pub struct Given(pub Vec<u8>);

impl TryRng for Given {
    type Error = Infallible;
    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        unimplemented!("bytes only")
    }
    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        unimplemented!("bytes only")
    }
    fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), Infallible> {
        dest.copy_from_slice(&self.0.drain(..dest.len()).collect::<Vec<_>>());
        Ok(())
    }
}

impl TryCryptoRng for Given {}
