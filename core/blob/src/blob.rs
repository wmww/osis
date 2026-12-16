//! Blob framing: the clear prefix (spec/wire.md §5), encryption to a blob and back, blob IDs,
//! the prefix-versus-header agreement check (spec/commits.md §4) and unit wraps (spec/crypto.md §4).

use crate::Error;
use osis_base::format::{BLOB_FRAMING_VERSION, MAX_BLOB, PREFIX_FIXED_LEN};
use osis_base::{BlobId, Time};
use osis_crypto::{CryptoRngCore, Secret32, decrypt_blob};

/// A blob's class (spec/wire.md §5, spec/sync-store.md §1): what a peer does with it. Durable
/// blobs are stored; ephemeral ones are held in memory only; relay-only ones are pushed to the
/// unit's current subscribers and held by nobody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Class {
    #[default]
    Durable = 0,
    Ephemeral = 1,
    Relay = 2,
}

impl Class {
    fn from_byte(b: u8) -> Option<Class> {
        [Class::Durable, Class::Ephemeral, Class::Relay].into_iter().find(|c| *c as u8 == b)
    }

    /// The class of a commit blob carrying a header with this ephemeral marker.
    pub fn of_marker(m: Option<osis_commit::EphClass>) -> Class {
        match m {
            None => Class::Durable,
            Some(osis_commit::EphClass::Plain) => Class::Ephemeral,
            Some(osis_commit::EphClass::Relay) => Class::Relay,
        }
    }

}

/// The clear prefix of a blob: salt, optional expiry, class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Prefix {
    salt: [u8; 16],
    expiry: Option<Time>,
    class: Class,
}

impl Prefix {
    /// A durable prefix; `Malformed` for an expiry of 0 (which means none on the wire).
    pub fn new(salt: [u8; 16], expiry: Option<Time>) -> Result<Prefix, Error> {
        if expiry == Some(Time(0)) {
            return Err(Error::Malformed("expiry 0"));
        }
        Ok(Prefix { salt, expiry, class: Class::Durable })
    }

    /// A random salt.
    pub fn random_salt(rng: &mut dyn CryptoRngCore) -> [u8; 16] {
        let mut s = [0u8; 16];
        rng.fill_bytes(&mut s);
        s
    }

    /// This prefix with class `c`.
    pub fn with_class(mut self, c: Class) -> Prefix {
        self.class = c;
        self
    }

    pub fn class(&self) -> Class {
        self.class
    }

    pub fn salt(&self) -> &[u8; 16] {
        &self.salt
    }
    pub fn expiry(&self) -> Option<Time> {
        self.expiry
    }
    /// Encoded length.
    pub fn len(&self) -> usize {
        PREFIX_FIXED_LEN
    }

    /// Never empty; for clippy's `len` convention.
    pub fn is_empty(&self) -> bool {
        false
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        out.push(BLOB_FRAMING_VERSION);
        out.extend_from_slice(&self.salt);
        out.extend_from_slice(&self.expiry.map_or(0, |t| t.0).to_le_bytes());
        out.push(self.class as u8);
        out
    }

    /// Parses the prefix at the start of `blob` (which may continue with ciphertext). An unknown
    /// framing version is `UnknownFraming` (parked: no expiry).
    pub fn parse(blob: &[u8]) -> Result<Prefix, Error> {
        let (&version, rest) = blob.split_first().ok_or(Error::Malformed("empty blob"))?;
        if version != BLOB_FRAMING_VERSION {
            return Err(Error::UnknownFraming(version));
        }
        let fixed = rest.get(..PREFIX_FIXED_LEN - 1).ok_or(Error::Malformed("short prefix"))?;
        let (salt, rest) = fixed.split_at(16);
        let (expiry, rest) = rest.split_at(8);
        let class = rest.first().and_then(|b| Class::from_byte(*b)).ok_or(Error::Malformed("blob class"))?;
        let mut s = [0u8; 16];
        s.copy_from_slice(salt);
        let mut e = [0u8; 8];
        e.copy_from_slice(expiry);
        let t = u64::from_le_bytes(e);
        Ok(Prefix { salt: s, expiry: (t != 0).then_some(Time(t)), class })
    }

    /// Whether this prefix is what an encryption of a commit's deltas computes (spec/commits.md
    /// §4, spec/sync-store.md §1): the same expiry and the class of the header's ephemeral marker.
    /// A mismatch makes the commit blob bad input.
    pub fn agrees(&self, expiry: Option<Time>, class: Class) -> bool {
        expiry == self.expiry && class == self.class
    }
}

/// A blob as a node that cannot read it sees it: its prefix, or none for an unknown framing version (spec/wire.md
/// §5: stored and relayed as a blob with no expiry). Checks `MAX_BLOB`.
pub fn clear_prefix(blob: &[u8]) -> Result<Option<Prefix>, Error> {
    check_size(blob)?;
    match Prefix::parse(blob) {
        Ok(p) if blob.len() >= p.len() + MIN_CIPHERTEXT => Ok(Some(p)),
        Ok(_) => Err(Error::Malformed("blob shorter than prefix and tag")),
        Err(Error::UnknownFraming(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// The prefix salt of a blob whose bytes begin with `head` (at least `SALT_END` of them), or none
/// for a short head or an unknown framing version.
pub fn prefix_salt(head: &[u8]) -> Option<[u8; 16]> {
    (head.first() == Some(&BLOB_FRAMING_VERSION)).then(|| head.get(1..SALT_END)?.try_into().ok()).flatten()
}

/// Where a blob's prefix salt ends: its first `SALT_END` bytes give `prefix_salt`.
pub const SALT_END: usize = 17;

/// Smallest ciphertext: one padded byte plus the 16-byte tag.
const MIN_CIPHERTEXT: usize = 17;

/// `Malformed` above `MAX_BLOB` (spec/wire.md §12).
pub fn check_size(blob: &[u8]) -> Result<(), Error> {
    if blob.len() > MAX_BLOB {
        return Err(Error::Malformed("blob above MAX_BLOB"));
    }
    Ok(())
}

/// Encrypts `plaintext` behind `prefix` under a fresh key (spec/crypto.md §4). Returns the blob
/// key and the blob; `TooLarge` above `MAX_BLOB`.
pub fn frame(prefix: &Prefix, plaintext: &[u8], rng: &mut dyn CryptoRngCore) -> Result<(Secret32, Vec<u8>), Error> {
    frame_under(osis_crypto::BlobKey::fresh(rng), prefix, plaintext)
}

/// `frame` under a fresh key made beforehand (a copy's section opens with it, spec/wire.md §4).
pub fn frame_under(key: osis_crypto::BlobKey, prefix: &Prefix, plaintext: &[u8]) -> Result<(Secret32, Vec<u8>), Error> {
    key.encrypt(&prefix.to_bytes(), plaintext).map_err(|e| match e {
        osis_crypto::Error::TooLarge => Error::TooLarge("blob above MAX_BLOB"),
        e => Error::Crypto(e),
    })
}

/// Parses the prefix and decrypts a blob; returns both.
pub fn open(blob: &[u8], key: &Secret32) -> Result<(Prefix, Vec<u8>), Error> {
    let p = Prefix::parse(blob)?;
    let pt = decrypt_blob(blob, p.len(), key)?;
    Ok((p, pt))
}

/// Blob ID = BLAKE3 of the whole blob.
pub fn blob_id(blob: &[u8]) -> BlobId {
    osis_crypto::blob_id(blob)
}

/// How a blob's key is given under a unit (spec/wire.md §5 Wrap): by its length, sealed (a filler
/// among them) or in the clear, as a role entry's is (spec/sync-store.md §2 Wraps).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Wrap {
    Sealed([u8; osis_crypto::WRAP_LEN]),
    Open([u8; osis_crypto::OPEN_WRAP_LEN]),
}

impl Wrap {
    /// One of another length is bad input.
    pub fn from_slice(b: &[u8]) -> Result<Wrap, Error> {
        match (b.try_into(), b.try_into()) {
            (Ok(s), _) => Ok(Wrap::Sealed(s)),
            (_, Ok(o)) => Ok(Wrap::Open(o)),
            _ => Err(Error::Malformed("wrap length")),
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        match self {
            Wrap::Sealed(b) => b,
            Wrap::Open(b) => b,
        }
    }

    pub fn is_open(&self) -> bool {
        matches!(self, Wrap::Open(_))
    }
}

/// The blob key a wrap gives, with the index of the secret that opened it (`None`: an open wrap).
/// `secrets` in the order to try them: the unit's read keys newest first, each followed by its
/// roles secret, then the roles secrets held alone (spec/wire.md §5 Wrap). `None` if none does (a
/// filler, or a key not held).
pub fn unwrap_any<'a>(secrets: impl IntoIterator<Item = &'a Secret32>, blob: &BlobId, wrap: &Wrap) -> Option<(Option<usize>, Secret32)> {
    let wrap = match wrap {
        Wrap::Open(w) => return osis_crypto::read_open_wrap(w).ok().map(|(k, _)| (None, k)),
        Wrap::Sealed(w) => w,
    };
    secrets.into_iter().enumerate().find_map(|(i, s)| osis_crypto::unwrap(s, blob, wrap).ok().map(|k| (Some(i), k)))
}

/// The fetch order of a wrap that opens (spec/crypto.md §4), else `None`.
pub fn wrap_order<'a>(secrets: impl IntoIterator<Item = &'a Secret32>, blob: &BlobId, wrap: &Wrap) -> Option<u64> {
    let wrap = match wrap {
        Wrap::Open(w) => return osis_crypto::read_open_wrap(w).ok().map(|x| x.1),
        Wrap::Sealed(w) => w,
    };
    secrets.into_iter().find_map(|s| osis_crypto::unwrap_order(s, blob, wrap).ok().map(|x| x.1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use osis_crypto::SeededRng;
    use proptest::prelude::*;

    // spec/wire.md §5: prefix layout, offsets and round trip: version, salt, expiry, class.
    #[test]
    fn layout() {
        let p = Prefix::new([7; 16], Some(Time(0x0102))).unwrap();
        let b = p.to_bytes();
        assert_eq!(b.len(), 26);
        assert_eq!(b[0], 1);
        assert_eq!(b[1..17], [7; 16]);
        assert_eq!(b[17..25], [2, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(b[25], 0);
        assert_eq!(Prefix::parse(&b).unwrap(), p);
        let none = Prefix::new([0; 16], None).unwrap();
        assert_eq!(none.to_bytes()[17..25], [0; 8]);
        assert_eq!(Prefix::parse(&none.to_bytes()).unwrap().expiry(), None);
        for c in [Class::Ephemeral, Class::Relay] {
            let e = none.clone().with_class(c);
            assert_eq!(e.to_bytes()[25], c as u8);
            assert_eq!(Prefix::parse(&e.to_bytes()).unwrap().class(), c);
        }
        let mut bad = none.to_bytes();
        bad[25] = 3;
        assert_eq!(Prefix::parse(&bad), Err(Error::Malformed("blob class")));
    }

    // spec/wire.md §5: rejections: short, unknown framing version, an expiry of 0.
    #[test]
    fn rejections() {
        let mut b = Prefix::new([0; 16], None).unwrap().to_bytes();
        assert!(Prefix::parse(&b[..25]).is_err());
        b.pop();
        assert!(Prefix::parse(&b).is_err());
        b[0] = 2;
        assert_eq!(Prefix::parse(&b), Err(Error::UnknownFraming(2)));
        assert_eq!(clear_prefix(&b), Ok(None));
        assert!(Prefix::new([0; 16], Some(Time(0))).is_err());
        // at most MAX_BLOB bytes
        let mut big = Prefix::new([0; 16], None).unwrap().to_bytes();
        big.resize(MAX_BLOB, 0);
        assert!(clear_prefix(&big).unwrap().is_some());
        big.push(0);
        assert_eq!(clear_prefix(&big), Err(Error::Malformed("blob above MAX_BLOB")));
    }

    // spec/crypto.md §4, spec/wire.md §5: a framed blob opens with its key; the prefix is
    // authenticated; blob ID is BLAKE3 of the whole; MAX_BLOB.
    #[test]
    fn frame_and_open() {
        let mut rng = SeededRng::from_u64(0);
        let p = Prefix::new(Prefix::random_salt(&mut rng), Some(Time(5))).unwrap();
        let (k, blob) = frame(&p, b"chunk", &mut rng).unwrap();
        assert_eq!(open(&blob, &k).unwrap(), (p.clone(), b"chunk".to_vec()));
        assert_eq!(blob_id(&blob).0, osis_base::hash::hash(&blob));
        assert_eq!(clear_prefix(&blob), Ok(Some(p.clone())));
        let mut t = blob.clone();
        t[20] ^= 1;
        assert!(open(&t, &k).is_err());
        assert!(matches!(frame(&p, &vec![0; MAX_BLOB], &mut rng), Err(Error::TooLarge(_))));
        assert!(clear_prefix(&vec![1; MAX_BLOB + 1]).is_err());
        assert!(clear_prefix(&p.to_bytes()).is_err());
    }

    // spec/commits.md §4: a commit blob's prefix agrees with its header by expiry and class only.
    #[test]
    fn agreement() {
        let p = Prefix::new([4; 16], Some(Time(10))).unwrap();
        assert!(p.agrees(Some(Time(10)), Class::Durable));
        assert!(!p.agrees(Some(Time(10)), Class::Ephemeral));
        assert!(!p.agrees(None, Class::Durable));
        assert!(!p.agrees(Some(Time(11)), Class::Durable));
    }

    // spec/crypto.md §4, spec/wire.md §5 Wrap: a sealed wrap opens under its secret, an open one under
    // none needed, a filler under none; another length is no wrap.
    #[test]
    fn wraps() {
        let (old, new) = (Secret32::from_bytes([1; 32]), Secret32::from_bytes([2; 32]));
        let (id, k) = (BlobId([3; 32]), Secret32::from_bytes([4; 32]));
        let w = Wrap::Sealed(osis_crypto::wrap(&old, &id, &k, 1).unwrap());
        assert_eq!(unwrap_any([&new, &old], &id, &w), Some((Some(1), k.clone())));
        let open = Wrap::Open(osis_crypto::open_wrap(&k, 7));
        assert_eq!(unwrap_any([], &id, &open), Some((None, k)));
        assert_eq!((wrap_order([], &id, &open), wrap_order([&new, &old], &id, &w)), (Some(7), Some(1)));
        for x in [w, open] {
            assert_eq!(Wrap::from_slice(x.as_bytes()).unwrap(), x);
            assert!(Wrap::from_slice(&x.as_bytes()[1..]).is_err());
        }
        assert_eq!(unwrap_any([&new, &old], &id, &Wrap::Sealed(osis_crypto::filler_wrap(&mut SeededRng::from_u64(0)))), None);
    }

    proptest! {
        // spec/wire.md §5: the parser never panics and accepts only what re-encodes to the same
        // bytes.
        #[test]
        fn parse_round_trip(b in proptest::collection::vec(any::<u8>(), 0..400)) {
            if let Ok(p) = Prefix::parse(&b) {
                prop_assert_eq!(&p.to_bytes()[..], &b[..p.len()]);
            }
        }
    }
}
