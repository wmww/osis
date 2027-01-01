//! BLAKE3 wrappers (spec/crypto.md §1, spec/data-model.md §7). `kdf` lives in osis-crypto.

/// Unkeyed BLAKE3: tids, commit IDs, blob IDs.
pub fn hash(data: &[u8]) -> [u8; 32] {
    *blake3::hash(data).as_bytes()
}

/// Keyed BLAKE3 (MAC mode).
pub fn keyed_hash(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    *blake3::keyed_hash(key, data).as_bytes()
}

/// BLAKE3 key derivation; `context` is a fixed domain string.
pub fn derive_key(context: &str, material: &[u8]) -> [u8; 32] {
    blake3::derive_key(context, material)
}

/// Incremental unkeyed or keyed hashing, for inputs that arrive in pieces.
#[derive(Clone, Debug)]
pub struct Hasher(blake3::Hasher);

impl Hasher {
    pub fn new() -> Hasher {
        Hasher(blake3::Hasher::new())
    }
    pub fn update(&mut self, data: &[u8]) -> &mut Hasher {
        self.0.update(data);
        self
    }
    pub fn finalize(&self) -> [u8; 32] {
        *self.0.finalize().as_bytes()
    }
    /// Extendable output: fills `out`.
    pub fn finalize_xof(&self, out: &mut [u8]) {
        self.0.finalize_xof().fill(out);
    }
}

impl Default for Hasher {
    fn default() -> Hasher {
        Hasher::new()
    }
}

/// The hasher of maps keyed by ids already spread (a hash, an address), kept to lookups: a
/// multiply-fold, then a mix under a per-process random seed so a peer choosing keys cannot
/// pick colliding ones; SipHash there cost a tenth of a sync history (every read inside a memo
/// notes one). One seed serves the whole process, so a history played twice in one process
/// iterates these maps alike, but an order drawn from one would escape the determinism check
/// and differ between processes.
#[derive(Clone, Copy, Default)]
pub struct Ids;

impl std::hash::BuildHasher for Ids {
    type Hasher = IdHasher;
    fn build_hasher(&self) -> IdHasher {
        static SEED: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        IdHasher(*SEED.get_or_init(|| std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), 0u8)))
    }
}

pub struct IdHasher(u64);

impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        // murmur3's finalizer: every input bit reaches every output bit
        let mut h = self.0;
        h = (h ^ (h >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        h = (h ^ (h >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.write_u64(u64::from(*b));
        }
    }
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(26) ^ x).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
}

/// What is looked for at every byte of something long (the forensic attack's keys and tags), by the 8 random bytes each
/// begins with: a place where none begins costs the lookup of a bit.
pub struct Sought<V> {
    by: std::collections::HashMap<u64, V, Ids>,
    /// A power of two of them, one in 16 set at most: those of the low bits of each beginning.
    bits: Vec<u64>,
}

impl<V> Default for Sought<V> {
    fn default() -> Self {
        Sought { by: Default::default(), bits: vec![0] }
    }
}

impl<V> Sought<V> {
    fn bit(&self, begins: u64) -> (usize, u64) {
        ((begins >> 6) as usize & (self.bits.len() - 1), 1 << (begins & 63))
    }

    fn mark(&mut self, begins: u64) {
        let (at, bit) = self.bit(begins);
        self.bits.iter_mut().skip(at).take(1).for_each(|w| *w |= bit);
    }

    /// Looks for what begins with `begins` too, `v` in place of what was looked for by it.
    pub fn insert(&mut self, begins: [u8; 8], v: V) {
        let begins = u64::from_le_bytes(begins);
        self.by.insert(begins, v);
        if self.by.len() * 16 > self.bits.len() * 64 {
            self.bits = vec![0; (self.by.len() / 2).next_power_of_two()];
            let all: Vec<u64> = self.by.keys().copied().collect();
            all.into_iter().for_each(|k| self.mark(k));
        } else {
            self.mark(begins);
        }
    }

    /// What `at` begins as, whatever follows.
    pub fn at(&self, at: &[u8]) -> Option<&V> {
        let begins = u64::from_le_bytes(*at.first_chunk()?);
        let (i, bit) = self.bit(begins);
        if self.bits.get(i)? & bit == 0 {
            return None;
        }
        self.by.get(&begins)
    }
}
