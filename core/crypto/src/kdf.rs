//! `kdf` (spec/crypto.md §1) and every domain string the spec uses: kdf purposes, BLAKE3
//! derive_key contexts and hash prefixes. Signature domains: `Domain`.

use crate::Secret32;
use osis_base::ActorId;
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
/// The signing key and the KEM key pair of an actor's key, from its seed (spec/crypto.md §3).
pub const SIGN: &str = "sign";
pub const KEM: &str = "kem";
/// What a data key is known by in its record.
pub const KEY_CHECK: &str = "key check";
/// The context of the seed of the public's key, whole (spec/crypto.md §3 The public).
pub const PUBLIC: &str = "osis v1 the public";
/// A derived data key from its base, the seed of its mint admin's acting key for read.
pub const DATA_KEY: &str = "data key";
/// A data key's roles secret.
pub const ROLES: &str = "roles";
/// A history entry's key.
pub const HISTORY: &str = "history";
/// Wrap key from a data key or roles secret (spec/crypto.md §4).
pub const WRAP: &str = "wrap";
/// Section key from a thing's data key or a blob key (spec/crypto.md §4).
pub const SECTION: &str = "section";
/// The key of who made a commit (spec/crypto.md §4 Inner author).
pub const INNER_AUTHOR: &str = "inner author";
/// The key of what a succession tells those behind its actor (spec/crypto.md §4 Told).
pub const TOLD: &str = "told";
/// The key of a role part's value hidden from all but the thing's readers (spec/crypto.md §4 Hidden value).
pub const HIDDEN: &str = "hidden";
/// Keyed content hashes (spec/crypto.md §5).
pub const DELTA: &str = "delta";
pub const LINK: &str = "link";
pub const LINK_TREE: &str = "link tree";
/// A piece's prefix salt, from the key keying its content hashes and its blob key (spec/crypto.md §5).
pub const PIECE_SALT: &str = "piece salt";
/// A record blob's key and prefix salt (spec/wire.md §3 Record blob).
pub const RECORD: &str = "record";
pub const RECORD_SALT: &str = "record salt";
/// The pair key of a record, or of a connection with none (`pair_key`).
pub const PAIR_KEY: &str = "pair key";
/// The address of a thing or an actor (`address`).
pub const ADDRESS: &str = "address";

/// A node's name for one of its actors, from its name key for that one (`node_name`), and that from the node's seed (`name_key`).
pub const NODE_NAME: &str = "node name";
pub const NAME_KEY: &str = "name key";
/// The nonce of a link's actor, from its seed (spec/wire.md §10).
pub const LINK_NONCE: &str = "link nonce";

/// What commits an actor to the thing it is of (`actor_of`).
pub const ACTOR_OF: &str = "actor of";

/// Every kdf purpose, for distinctness checks and vectors.
pub const PURPOSES: [&str; 23] = [SIGN, KEM, KEY_CHECK, DATA_KEY, ROLES, HISTORY, WRAP, SECTION, INNER_AUTHOR, TOLD, HIDDEN, DELTA, LINK, LINK_TREE, PIECE_SALT, RECORD, RECORD_SALT, PAIR_KEY, ADDRESS, NODE_NAME, NAME_KEY, LINK_NONCE, ACTOR_OF];

// Full derive_key contexts used directly (not through `kdf`).
/// Dedup secret from the creation nonce (spec/crypto.md §3).
pub const DEDUP: &str = "osis v1 dedup";
/// The key of a header's linked lists, from its skeleton (spec/wire.md §4).
pub const HEADER_LIST: &str = "osis v1 header list";
/// Hybrid KEM combiner (spec/crypto.md §1).
pub const HYBRID_KEM: &str = "osis v1 hybrid kem";

/// The pair key from two nodes' nonces (spec/sync-opens.md §5), or from a connection's
/// challenges where no record is kept (spec/sync-opens.md §5).
pub fn pair_key(a: &[u8; 32], b: &[u8; 32]) -> Secret32 {
    kdf(PAIR_KEY, a, b)
}

/// The key of a node's name for its actor `of`, or as the public for the peer of name `of`, from the node's seed
/// (spec/sync-opens.md §2). Two of one node tell nobody that they are.
pub fn name_key(seed: &Secret32, of: &[u8; 32]) -> [u8; 32] {
    *kdf(NAME_KEY, seed.expose(), of).expose()
}

/// The name by which others find a node as its actor `actor`. Its key, which the node alone can give, shows that the name is that
/// actor's: no other makes the same.
pub fn node_name(key: &[u8; 32], actor: &ActorId) -> [u8; 32] {
    *kdf(NODE_NAME, key, actor.as_bytes()).expose()
}

/// The tag by which a dialer looks for the node named `name` on this connection: only who knows the name tells what it
/// asks for, and a tag sent to one listener is none at another.
pub fn seek_tag(name: &[u8; 32], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    connection_tag(name, b"seek", key, dialer, listener)
}

/// The tag a dialer sends for a record it holds with pair key `r` on this connection
/// (`dialer` and `listener` its Hello challenges, `key` the transport key it dialed): only who holds
/// of r computes it, and a tag sent to one listener is no tag at another.
pub fn resume_tag(r: &[u8; 32], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    connection_tag(r, b"resume", key, dialer, listener)
}

/// The listener's answer to a tag it matched: shows it holds r, and differs from the tag it
/// answers, so echoing the dialer's own value proves nothing.
pub fn resumed_tag(r: &[u8; 32], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    connection_tag(r, b"resumed", key, dialer, listener)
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

fn connection_tag(r: &[u8; 32], word: &[u8], key: &[u8; 32], dialer: &[u8; 32], listener: &[u8; 32]) -> [u8; 32] {
    let mut h = blake3::Hasher::new_keyed(r);
    h.update(word);
    h.update(key);
    h.update(dialer);
    h.update(listener);
    *h.finalize().as_bytes()
}

/// The address `kdf("address", id)` of a thing's tid or an actor's ID (spec/wire.md §8): the same for its life.
pub fn address(id: &[u8]) -> [u8; 32] {
    *kdf(ADDRESS, id, &[]).expose()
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
        all.extend([DEDUP, HEADER_LIST, HYBRID_KEM, "osis v1 gear table"].map(String::from));
        all.extend(Domain::ALL.iter().map(|d| d.as_str().to_string()));
        let set: BTreeSet<&String> = all.iter().collect();
        assert_eq!(set.len(), all.len());
        assert_eq!(all.len(), PURPOSES.len() + 4 + Domain::ALL.len());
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
