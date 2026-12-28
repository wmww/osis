//! Stamps and deletes (spec/sync-store.md §4, spec/wire.md §9): what a writer of a unit's thing signs
//! for nodes that cannot read it, with the path it writes along. Whether that path gives write is
//! judged by the grants a node holds now; here is only whose signature it is, and over what.

use crate::cbor::get_bytes;
use crate::{Error, UnitName, Wrap};
use osis_base::cbor::encode;
use osis_base::{BlobId, KeyActorId, Tid, Value};
use osis_commit::Path;
use osis_crypto::{CryptoRng, Domain, Signature, SigningSecret, VerifyingKey};
use std::sync::Arc;

/// Whom something is signed as, by which key actor, along which path to the unit's thing: a header's
/// fields 1 and 2, the path naming its author as purge author.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Along {
    pub author: Tid,
    /// The key actor, where `author`'s record names another.
    pub key: Option<KeyActorId>,
    /// Its `purge` is 0.
    pub path: Path,
}

impl Along {
    /// BLAKE3 of canonical `[author, path]`: one per author and path.
    pub fn id(&self) -> [u8; 32] {
        osis_base::hash::hash(&encode(&Value::List(self.to_values().to_vec())))
    }

    fn to_values(&self) -> [Value; 2] {
        let author = Value::bytes(self.author.as_bytes());
        let author = match &self.key {
            None => author,
            Some(k) => Value::List(vec![author, Value::bytes(&k.0)]),
        };
        [author, self.path.to_value()]
    }

    fn from_values(author: &Value, path: &Value) -> Result<Along, Error> {
        let (author, key) = match author {
            Value::List(x) => match x.as_slice() {
                [t, k] => (t, Some(KeyActorId(get_bytes(k, "signing key actor")?))),
                _ => return Err(Error::Malformed("signing author")),
            },
            t => (t, None),
        };
        let author = Tid::from_bytes(get_bytes(author, "signing author")?);
        let path = Path::from_value(path, &author)?;
        if path.purge != 0 {
            return Err(Error::Malformed("a stamp or delete with a purge author"));
        }
        Ok(Along { author, key, path })
    }

    /// BLAKE3 of canonical `[unit, what.., author, path]`.
    fn digest<const N: usize>(&self, unit: &UnitName, what: [Value; N]) -> [u8; 32] {
        let mut v = vec![Value::bytes(&unit.0)];
        v.extend(what);
        v.extend(self.to_values());
        osis_base::hash::hash(&encode(&Value::List(v)))
    }
}

/// A stamp `[author, path, sig]`: it vouches for one entry, a blob and its wrap, under one unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// Shared: a writer stamps its entries of a unit alike.
    pub by: Arc<Along>,
    pub sig: Signature,
}

impl Stamp {
    fn digest(by: &Along, unit: &UnitName, blob: &BlobId, wrap: &Wrap) -> [u8; 32] {
        by.digest(unit, [Value::bytes(&blob.0), Value::bytes(wrap.as_bytes())])
    }

    pub fn sign(key: &SigningSecret, by: Arc<Along>, unit: &UnitName, blob: &BlobId, wrap: &Wrap, rng: &mut dyn CryptoRng) -> Result<Stamp, Error> {
        let sig = key.sign(Domain::Stamp, &Stamp::digest(&by, unit, blob, wrap), rng)?;
        Ok(Stamp { by, sig })
    }

    /// Whether it is `key`'s, the signing key of the key actor it names, for this entry.
    pub fn verify(&self, key: &VerifyingKey, unit: &UnitName, blob: &BlobId, wrap: &Wrap) -> Result<(), Error> {
        key.verify(Domain::Stamp, &Stamp::digest(&self.by, unit, blob, wrap), &self.sig).map_err(|_| Error::Verify("stamp"))
    }

    pub fn to_value(&self) -> Value {
        signed_value(&self.by, &self.sig)
    }

    pub fn from_value(v: &Value) -> Result<Stamp, Error> {
        signed_from(v).map(|(by, sig)| Stamp { by: Arc::new(by), sig })
    }
}

fn signed_value(by: &Along, sig: &Signature) -> Value {
    let [a, p] = by.to_values();
    Value::List(vec![a, p, Value::bytes(sig.as_bytes())])
}

fn signature(v: &Value) -> Result<Signature, Error> {
    let Value::Bytes(b) = v else { return Err(Error::Malformed("stamp or delete signature")) };
    Signature::from_slice(b).map_err(|_| Error::Malformed("stamp or delete signature"))
}

fn signed_from(v: &Value) -> Result<(Along, Signature), Error> {
    let Value::List(x) = v else { return Err(Error::Malformed("stamp or delete")) };
    let [author, path, sig] = x.as_slice() else { return Err(Error::Malformed("stamp or delete")) };
    Ok((Along::from_values(author, path)?, signature(sig)?))
}

/// A delete of one entry, an item `[blob_id, Opt(salt), delete]` of a Delete (spec/wire.md §11.2),
/// `delete` `[author, path, sig]`. `salt`: a freed link's delete names the piece salt its thing
/// gives it, and is taken only for a blob whose prefix bears it (spec/sync-store.md §6 Delete).
///
/// Invariant: signed for one receiver on one connection (`to`, `osis_crypto::proof_digest` as the key actor signing it proves
/// there). What a store holds beside the entry decides whether it may go, so a store that takes a delete cannot
/// have another take it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteItem {
    pub blob: BlobId,
    pub salt: Option<[u8; 16]>,
    pub by: Along,
    pub sig: Signature,
}

fn opt_salt(salt: Option<&[u8; 16]>) -> Value {
    Value::List(salt.map(|s| Value::bytes(s)).into_iter().collect())
}

impl DeleteItem {
    fn digest(by: &Along, unit: &UnitName, to: &[u8; 32], blob: &BlobId, salt: Option<&[u8; 16]>) -> [u8; 32] {
        by.digest(unit, [Value::bytes(to), Value::bytes(&blob.0), opt_salt(salt)])
    }

    pub fn sign(key: &SigningSecret, by: Along, unit: &UnitName, to: &[u8; 32], blob: BlobId, salt: Option<[u8; 16]>, rng: &mut dyn CryptoRng) -> Result<DeleteItem, Error> {
        let sig = key.sign(Domain::Delete, &DeleteItem::digest(&by, unit, to, &blob, salt.as_ref()), rng)?;
        Ok(DeleteItem { blob, salt, by, sig })
    }

    /// Whether it is `key`'s, the signing key of the key actor it names, under `unit`, said to `to`.
    pub fn verify(&self, key: &VerifyingKey, unit: &UnitName, to: &[u8; 32]) -> Result<(), Error> {
        key.verify(Domain::Delete, &DeleteItem::digest(&self.by, unit, to, &self.blob, self.salt.as_ref()), &self.sig).map_err(|_| Error::Verify("delete signature"))
    }

    /// Whether the item applies to blob bytes `blob`: it names no salt, or `blob`'s prefix bears
    /// the salt it names.
    pub fn bears(&self, blob: &[u8]) -> bool {
        self.salt.is_none_or(|s| crate::prefix_salt(blob) == Some(s))
    }

    pub fn to_value(&self) -> Value {
        Value::List(vec![Value::bytes(&self.blob.0), opt_salt(self.salt.as_ref()), signed_value(&self.by, &self.sig)])
    }

    pub fn from_value(v: &Value) -> Result<DeleteItem, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("delete item")) };
        let [blob, Value::List(salt), signed] = items.as_slice() else { return Err(Error::Malformed("delete item")) };
        let salt = match salt.as_slice() {
            [] => None,
            [s] => Some(get_bytes(s, "delete salt")?),
            _ => return Err(Error::Malformed("delete salt")),
        };
        let (by, sig) = signed_from(signed)?;
        Ok(DeleteItem { blob: BlobId(get_bytes(blob, "delete blob")?), salt, by, sig })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Unit;
    use osis_crypto::Secret32;

    fn t(n: u8) -> Tid {
        Tid::from_bytes([n; 24])
    }

    fn key(n: u8) -> SigningSecret {
        SigningSecret::from_seed(&Secret32::from_bytes([n; 32]))
    }

    fn along() -> Along {
        Along { author: t(1), key: None, path: Path { purge: 0, things: vec![t(2)], direct: 0 } }
    }

    /// `along()` changed in each thing a signature must bind.
    fn others() -> [Along; 3] {
        [Along { author: t(9), ..along() }, Along { key: Some(KeyActorId([7; 32])), ..along() }, Along { path: Path::default(), ..along() }]
    }

    // spec/wire.md §9: a stamp is its key's alone, for one unit, blob and wrap, as whom and along what
    // path it says
    #[test]
    fn a_stamp_binds_what_it_says() {
        let (u, b, w) = (Unit::kept(t(3)).name(), BlobId([1; 32]), Wrap::Sealed([2; 57]));
        let vk = key(1).verifying_key().clone();
        let s = Stamp::sign(&key(1), Arc::new(along()), &u, &b, &w, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        s.verify(&vk, &u, &b, &w).unwrap();
        assert!(s.verify(key(2).verifying_key(), &u, &b, &w).is_err(), "another's key");
        assert!(s.verify(&vk, &Unit::thing(t(3)).name(), &b, &w).is_err(), "another unit");
        assert!(s.verify(&vk, &u, &BlobId([2; 32]), &w).is_err(), "another blob");
        assert!(s.verify(&vk, &u, &b, &Wrap::Sealed([3; 57])).is_err(), "another wrap");
        for by in others().map(Arc::new) {
            assert!(Stamp { by: by.clone(), ..s.clone() }.verify(&vk, &u, &b, &w).is_err(), "{by:?}");
            let own = Stamp::sign(&key(1), by, &u, &b, &w, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
            assert_eq!(Stamp::from_value(&own.to_value()).unwrap(), own);
        }
        let purged = Stamp { by: Arc::new(Along { path: Path::through(t(2)), ..along() }), ..s };
        assert!(Stamp::from_value(&purged.to_value()).is_err(), "a path naming a purge author");
    }

    // spec/wire.md §9, §11.2 Delete: the same of a delete, which binds its salt, whether it names
    // one, and whom it is said to; no stamp is a delete
    #[test]
    fn a_delete_binds_what_it_says() {
        let (u, b) = (Unit::kept(t(3)).name(), BlobId([1; 32]));
        let vk = key(1).verifying_key().clone();
        let to = osis_crypto::proof_digest(false, &[8; 32], &[9; 32]);
        for salt in [None, Some([5; 16])] {
            let d = DeleteItem::sign(&key(1), along(), &u, &to, b, salt, &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
            d.verify(&vk, &u, &to).unwrap();
            for other in [(true, [8; 32], [9; 32]), (false, [7; 32], [9; 32]), (false, [8; 32], [7; 32])] {
                assert!(d.verify(&vk, &u, &osis_crypto::proof_digest(other.0, &other.1, &other.2)).is_err(), "said to another");
            }
            assert_eq!(DeleteItem::from_value(&d.to_value()).unwrap(), d);
            assert!(d.verify(key(2).verifying_key(), &u, &to).is_err(), "another's key");
            assert!(d.verify(&vk, &Unit::thing(t(3)).name(), &to).is_err(), "another unit");
            assert!(DeleteItem { blob: BlobId([2; 32]), ..d.clone() }.verify(&vk, &u, &to).is_err(), "another blob");
            assert!(DeleteItem { salt: Some([6; 16]), ..d.clone() }.verify(&vk, &u, &to).is_err(), "another salt");
            for by in others() {
                assert!(DeleteItem { by, ..d.clone() }.verify(&vk, &u, &to).is_err());
            }
        }
        let s = Stamp::sign(&key(1), Arc::new(along()), &u, &b, &Wrap::Open([0; 41]), &mut osis_crypto::SeededRng::from_u64(0)).unwrap();
        assert!(DeleteItem { blob: b, salt: None, by: along(), sig: s.sig }.verify(&vk, &u, &to).is_err(), "a stamp");
    }
}
