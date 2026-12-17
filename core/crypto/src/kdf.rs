//! `kdf` (spec/crypto.md §1) and every domain string the spec uses: kdf purposes, BLAKE3
//! derive_key contexts and hash prefixes. Signature domains: `Domain`.

use crate::Secret32;
use zeroize::{Zeroize, Zeroizing};

/// `kdf(purpose, secret, input) = keyed_hash(derive_key("osis v1 " + purpose, secret), input)`.
/// Callers deriving a public value (a hash, a nonce) copy it out of the `Secret32`.
pub fn kdf(purpose: &str, secret: &[u8], input: &[u8]) -> Secret32 {
    Secret32::from_bytes(blake3::keyed_hash(&kdf_key(purpose, secret), input).into())
}

/// The XOF form of `kdf`, filling `out` (spec/crypto.md §1: where more than 32 bytes are needed).
pub fn kdf_xof(purpose: &str, secret: &[u8], input: &[u8], out: &mut [u8]) {
    let mut h = blake3::Hasher::new_keyed(&kdf_key(purpose, secret));
    h.update(input);
    let mut reader = h.finalize_xof();
    reader.fill(out);
    reader.zeroize();
    h.zeroize();
}

fn kdf_key(purpose: &str, secret: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut h = blake3::Hasher::new_derive_key(&format!("{PREFIX}{purpose}"));
    h.update(secret);
    let k = Zeroizing::new(h.finalize().into());
    h.zeroize();
    k
}

/// Prefix of every derive_key context.
pub const PREFIX: &str = "osis v1 ";

// kdf purposes (without `PREFIX`).
/// A key actor's signing key and KEM key pair from its seed, and any KEM key pair (spec/crypto.md §3).
pub const SIGN: &str = "sign";
pub const KEM: &str = "kem";
/// The secret a read key's actor key comes from.
pub const ACTOR_KEM: &str = "actor kem";
/// What a read key is known by in its record.
pub const KEY_CHECK: &str = "key check";
/// A derived read key from its base.
pub const THING_READ: &str = "thing read";
/// A read key's roles secret.
pub const ROLES: &str = "roles";
/// A history entry's key.
pub const HISTORY: &str = "history";
/// Wrap key from a read key or roles secret (spec/crypto.md §4).
pub const WRAP: &str = "wrap";
/// Section key from a thing's read key or a blob key (spec/crypto.md §4).
pub const SECTION: &str = "section";
/// A thing's path key in a split commit, and its entry's commitment (spec/crypto.md §4 Path entry).
pub const PATH: &str = "path";
pub const PATH_COMMIT: &str = "path commit";
/// Keyed content hashes (spec/crypto.md §5).
pub const DELTA: &str = "delta";
pub const LINK: &str = "link";
pub const LINK_TREE: &str = "link tree";
/// A piece's prefix salt, from the key keying its content hashes and its blob key (spec/crypto.md §5).
pub const PIECE_SALT: &str = "piece salt";
/// The pair key of a record, or of a connection with none (`pair_key`).
pub const PAIR_KEY: &str = "pair key";
/// A thing actor's name on one connection, and the answer to a challenge (`proofs`).
pub const ACTOR_NAME: &str = "actor name";
pub const KEY_PROOF: &str = "key proof";
/// A thing's address (`address`).
pub const ADDRESS: &str = "address";
/// A grant's mark in a role commit's header (spec/commits.md §2 Marks).
pub const GRANT_MARK: &str = "grant mark";
/// What marks are made of and a leave opens, and what box names are made of, each from a grant's secret
/// (spec/commits.md §2, spec/keys.md §3 Box names): who has the one has not the other.
pub const MARK_SECRET: &str = "mark secret";
pub const BOX_SECRET: &str = "box secret";
/// A box's name, and a key it is sealed to as its name gives it.
pub const BOX_NAME: &str = "box name";
pub const BOX_KEY: &str = "box key";
/// The secret of a mint admin's record grant, from the creation nonce.
pub const RECORD_GRANT: &str = "record grant";

/// Every kdf purpose, for distinctness checks and vectors.
pub const PURPOSES: [&str; 25] = [SIGN, KEM, ACTOR_KEM, KEY_CHECK, THING_READ, ROLES, HISTORY, WRAP, SECTION, PATH, PATH_COMMIT, DELTA, LINK, LINK_TREE, PIECE_SALT, PAIR_KEY, ACTOR_NAME, KEY_PROOF, ADDRESS, GRANT_MARK, MARK_SECRET, BOX_SECRET, BOX_NAME, BOX_KEY, RECORD_GRANT];

// Full derive_key contexts used directly (not through `kdf`).
/// Dedup secret from the creation nonce (spec/crypto.md §3).
pub const DEDUP: &str = "osis v1 dedup";
/// Hybrid KEM combiner (spec/crypto.md §1).
pub const HYBRID_KEM: &str = "osis v1 hybrid kem";

/// The pair key from two nodes' nonces (spec/sync-opens.md §5), or from a connection's
/// challenges where no record is kept (spec/sync-opens.md §5).
pub fn pair_key(a: &[u8; 32], b: &[u8; 32]) -> Secret32 {
    kdf(PAIR_KEY, a, b)
}

/// The tag a dialer sends for a record it holds with pair key `r` on this connection
/// (`dialer` and `listener` its Hello challenges, `key` the transport key it dialed): only a holder
/// of r computes it, and a tag sent to one listener is no tag at another.
pub fn resume_tag(r: &[u8; 32], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    resume_hash(r, b"resume", key, dialer, listener)
}

/// The listener's answer to a tag it matched: shows it holds r, and differs from the tag it
/// answers, so echoing the dialer's own value proves nothing.
pub fn resumed_tag(r: &[u8; 32], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    resume_hash(r, b"resumed", key, dialer, listener)
}

/// A connection's place among the connections of one record (spec/sync-opens.md §5, pair key): the
/// smaller is kept. Both ends compute it from what the connection showed, so they agree whatever
/// order the connections' answers arrived in.
pub fn connection_order(r: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new_keyed(r);
    h.update(dialer);
    h.update(listener);
    *h.finalize().as_bytes()
}

fn resume_hash(r: &[u8; 32], word: &[u8], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new_keyed(r);
    h.update(word);
    h.update(key);
    h.update(dialer);
    h.update(listener);
    *h.finalize().as_bytes()
}

/// A thing's address `kdf("address", tid)` (spec/wire.md §8): public, the same for its life.
pub fn address(tid: &[u8; osis_base::format::TID_LEN]) -> [u8; 32] {
    *kdf(ADDRESS, tid, &[]).expose()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Domain;
    use std::collections::BTreeSet;

    // spec/crypto.md §1, §2: every context, prefix and signature domain is distinct.
    #[test]
    fn strings_distinct() {
        let mut all: Vec<String> = PURPOSES.iter().map(|p| format!("{PREFIX}{p}")).collect();
        all.extend([DEDUP, HYBRID_KEM, "osis v1 gear table"].map(String::from));
        all.extend(Domain::ALL.iter().map(|d| d.as_str().to_string()));
        let set: BTreeSet<&String> = all.iter().collect();
        assert_eq!(set.len(), all.len());
        assert_eq!(all.len(), PURPOSES.len() + 3 + Domain::ALL.len());
    }

    // spec/crypto.md §1: kdf = keyed_hash(derive_key("osis v1 " + purpose, secret), input).
    #[test]
    fn kdf_definition() {
        let secret = [0x11; 32];
        let k = blake3::derive_key("osis v1 wrap", &secret);
        assert_eq!(kdf(WRAP, &secret, b"in").expose(), blake3::keyed_hash(&k, b"in").as_bytes());
        let mut out = [0u8; 96];
        kdf_xof(KEM, &secret, b"", &mut out);
        assert_eq!(out[..32], kdf(KEM, &secret, b"").expose()[..]);
        assert_ne!(kdf(LINK, &secret, b"x"), kdf(LINK_TREE, &secret, b"x"));
    }
}
