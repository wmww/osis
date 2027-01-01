//! Stamps and deletes (spec/sync-store.md §4, spec/wire.md §9): what a writer of a unit's thing signs
//! for nodes that cannot read it. Whether its actor has write is judged by the grants a node holds now, and whose its keys
//! are by the actor's; here is only whose signatures they are, and over what.

use crate::cbor::get_bytes;
use crate::{Error, UnitName, Wrap};
use osis_base::cbor::encode;
use osis_base::{ActingKey, BlobId, SignedBy, Value};
use osis_crypto::{CryptoRng, Domain, Signatures, ActingSecrets};
use std::sync::Arc;

/// BLAKE3 of canonical `[unit, what.., actor, [key_id+]]`.
fn digest<const N: usize>(by: &SignedBy, unit: &UnitName, what: [Value; N]) -> [u8; 32] {
    let mut v = vec![Value::bytes(&unit.0)];
    v.extend(what);
    v.extend(by.to_values());
    osis_base::hash::hash(&encode(&Value::List(v)))
}

/// A stamp `[actor, [key_id+], [sig+]]`: it vouches for one entry, a blob and its wrap, under one unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// Shared: a writer stamps its entries alike.
    pub by: Arc<SignedBy>,
    pub sigs: Signatures,
}

impl Stamp {
    fn digest(by: &SignedBy, unit: &UnitName, blob: &BlobId, wrap: &Wrap) -> [u8; 32] {
        digest(by, unit, [Value::bytes(&blob.0), Value::bytes(wrap.as_bytes())])
    }

    pub fn sign(by: &ActingSecrets, unit: &UnitName, blob: &BlobId, wrap: &Wrap, rng: &mut dyn CryptoRng) -> Result<Stamp, Error> {
        let sigs = by.sign(Domain::Stamp, &Stamp::digest(by.by(), unit, blob, wrap), rng)?;
        Ok(Stamp { by: Arc::new(by.by().clone()), sigs })
    }

    /// Whether each key it names signed for this entry: `keys` are those, in its order.
    pub fn verify(&self, keys: &[ActingKey], unit: &UnitName, blob: &BlobId, wrap: &Wrap) -> Result<(), Error> {
        self.sigs.verify(Domain::Stamp, &Stamp::digest(&self.by, unit, blob, wrap), &self.by, keys).map_err(|_| Error::Verify("stamp"))
    }

    pub fn to_value(&self) -> Value {
        signed_value(&self.by, &self.sigs)
    }

    pub fn from_value(v: &Value) -> Result<Stamp, Error> {
        signed_from(v).map(|(by, sigs)| Stamp { by: Arc::new(by), sigs })
    }
}

fn signed_value(by: &SignedBy, sigs: &Signatures) -> Value {
    let [actor, keys] = by.to_values();
    Value::List(vec![actor, keys, sigs.to_value()])
}

fn signed_from(v: &Value) -> Result<(SignedBy, Signatures), Error> {
    const BAD: Error = Error::Malformed("stamp or delete");
    let Value::List(x) = v else { return Err(BAD) };
    let [actor, keys, sigs] = x.as_slice() else { return Err(BAD) };
    let (by, sigs) = (SignedBy::from_values(actor, keys).ok_or(BAD)?, Signatures::from_value(sigs).ok_or(BAD)?);
    if sigs.iter().len() != by.keys().len() {
        return Err(BAD);
    }
    Ok((by, sigs))
}

/// A delete of one entry, an item `[blob_id, Opt(salt), delete]` of a Delete (spec/wire.md §11.2),
/// `delete` `[actor, [key_id+], [sig+]]`. `salt`: a freed link's delete names the piece salt its thing
/// gives it, and is taken only for a blob whose prefix bears it (spec/sync-store.md §6 Delete).
///
/// Invariant: signed for one receiver on one connection (`to`, `osis_crypto::proof_digest` as who signs it proves
/// there). What a store holds beside the entry decides whether it may go, so a store that takes a delete cannot
/// have another take it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteItem {
    pub blob: BlobId,
    pub salt: Option<[u8; 16]>,
    pub by: SignedBy,
    pub sigs: Signatures,
}

fn opt_salt(salt: Option<&[u8; 16]>) -> Value {
    Value::List(salt.map(|s| Value::bytes(s)).into_iter().collect())
}

impl DeleteItem {
    fn digest(by: &SignedBy, unit: &UnitName, to: &[u8; 32], blob: &BlobId, salt: Option<&[u8; 16]>) -> [u8; 32] {
        digest(by, unit, [Value::bytes(to), Value::bytes(&blob.0), opt_salt(salt)])
    }

    pub fn sign(by: &ActingSecrets, unit: &UnitName, to: &[u8; 32], blob: BlobId, salt: Option<[u8; 16]>, rng: &mut dyn CryptoRng) -> Result<DeleteItem, Error> {
        let sigs = by.sign(Domain::Delete, &DeleteItem::digest(by.by(), unit, to, &blob, salt.as_ref()), rng)?;
        Ok(DeleteItem { blob, salt, by: by.by().clone(), sigs })
    }

    /// Whether each key it names signed it under `unit`, said to `to`: `keys` are those, in its order.
    pub fn verify(&self, keys: &[ActingKey], unit: &UnitName, to: &[u8; 32]) -> Result<(), Error> {
        self.sigs.verify(Domain::Delete, &DeleteItem::digest(&self.by, unit, to, &self.blob, self.salt.as_ref()), &self.by, keys).map_err(|_| Error::Verify("delete signature"))
    }

    /// Whether the item applies to blob bytes `blob`: it names no salt, or `blob`'s prefix bears
    /// the salt it names.
    pub fn bears(&self, blob: &[u8]) -> bool {
        self.salt.is_none_or(|s| crate::prefix_salt(blob) == Some(s))
    }

    pub fn to_value(&self) -> Value {
        Value::List(vec![Value::bytes(&self.blob.0), opt_salt(self.salt.as_ref()), signed_value(&self.by, &self.sigs)])
    }

    pub fn from_value(v: &Value) -> Result<DeleteItem, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("delete item")) };
        let [blob, Value::List(salt), signed] = items.as_slice() else { return Err(Error::Malformed("delete item")) };
        let salt = match salt.as_slice() {
            [] => None,
            [s] => Some(get_bytes(s, "delete salt")?),
            _ => return Err(Error::Malformed("delete salt")),
        };
        let (by, sigs) = signed_from(signed)?;
        Ok(DeleteItem { blob: BlobId(get_bytes(blob, "delete blob")?), salt, by, sigs })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Unit;
    use osis_base::ActorId;
    use osis_crypto::{ActingSecret, Secret32, SeededRng};

    fn t(n: u8) -> ActorId {
        ActorId::from_bytes([n; 32])
    }

    fn secret(n: u8) -> ActingSecret {
        ActingSecret::from_seed(&Secret32::from_bytes([n; 32]))
    }

    fn acting_keys(actor: u8, keys: &[u8]) -> ActingSecrets {
        ActingSecrets::new(t(actor), keys.iter().map(|k| secret(*k))).unwrap()
    }

    fn keys(by: &SignedBy) -> Vec<ActingKey> {
        by.keys().iter().map(|i| [1, 2].map(secret).iter().find(|k| k.id() == *i).unwrap().key().clone()).collect()
    }

    // spec/wire.md §9: a stamp is of the keys it names alone, for one unit, blob and wrap, as the actor it says
    #[test]
    fn a_stamp_binds_what_it_says() {
        let (u, b, w) = (Unit::Kept(osis_base::Tid::from_bytes([3; 24])).name(), BlobId([1; 32]), Wrap::Sealed([2; 57]));
        for by in [acting_keys(1, &[1]), acting_keys(1, &[1, 2])] {
            let s = Stamp::sign(&by, &u, &b, &w, &mut SeededRng::from_u64(0)).unwrap();
            assert_eq!(Stamp::from_value(&s.to_value()).unwrap(), s);
            let k = keys(&s.by);
            s.verify(&k, &u, &b, &w).unwrap();
            assert!(s.verify(&[secret(3).key().clone()], &u, &b, &w).is_err(), "another's key");
            assert!(s.verify(&k, &Unit::Thing(osis_base::Tid::from_bytes([3; 24])).name(), &b, &w).is_err(), "another unit");
            assert!(s.verify(&k, &u, &BlobId([2; 32]), &w).is_err(), "another blob");
            assert!(s.verify(&k, &u, &b, &Wrap::Sealed([3; 57])).is_err(), "another wrap");
            let as_other = Stamp { by: Arc::new(SignedBy::new(t(9), s.by.keys().iter().copied()).unwrap()), ..s };
            assert!(as_other.verify(&k, &u, &b, &w).is_err(), "another actor");
        }
        // a signature short of the keys named is no stamp
        let two = Stamp::sign(&acting_keys(1, &[1, 2]), &u, &b, &w, &mut SeededRng::from_u64(0)).unwrap();
        let one = Stamp::sign(&acting_keys(1, &[1]), &u, &b, &w, &mut SeededRng::from_u64(0)).unwrap();
        assert!(Stamp::from_value(&Stamp { sigs: one.sigs, ..two }.to_value()).is_err());
    }

    // spec/wire.md §9, §11.2 Delete: the same of a delete, which binds its salt, whether it names
    // one, and whom it is said to; no stamp is a delete
    #[test]
    fn a_delete_binds_what_it_says() {
        let (u, b, by) = (Unit::Kept(osis_base::Tid::from_bytes([3; 24])).name(), BlobId([1; 32]), acting_keys(1, &[1]));
        let k = keys(by.by());
        let to = osis_crypto::proof_digest(false, &[8; 32], &[9; 32], by.by());
        for salt in [None, Some([5; 16])] {
            let d = DeleteItem::sign(&by, &u, &to, b, salt, &mut SeededRng::from_u64(0)).unwrap();
            d.verify(&k, &u, &to).unwrap();
            for other in [(true, [8; 32], [9; 32]), (false, [7; 32], [9; 32]), (false, [8; 32], [7; 32])] {
                assert!(d.verify(&k, &u, &osis_crypto::proof_digest(other.0, &other.1, &other.2, by.by())).is_err(), "said to another");
            }
            assert_eq!(DeleteItem::from_value(&d.to_value()).unwrap(), d);
            assert!(d.verify(&k, &Unit::Thing(osis_base::Tid::from_bytes([3; 24])).name(), &to).is_err(), "another unit");
            assert!(DeleteItem { blob: BlobId([2; 32]), ..d.clone() }.verify(&k, &u, &to).is_err(), "another blob");
            assert!(DeleteItem { salt: Some([6; 16]), ..d.clone() }.verify(&k, &u, &to).is_err(), "another salt");
            assert!(DeleteItem { by: SignedBy::new(t(9), d.by.keys().iter().copied()).unwrap(), ..d }.verify(&k, &u, &to).is_err(), "another actor");
        }
        let s = Stamp::sign(&by, &u, &b, &Wrap::Open([0; 41]), &mut SeededRng::from_u64(0)).unwrap();
        assert!(DeleteItem { blob: b, salt: None, by: by.by().clone(), sigs: s.sigs }.verify(&k, &u, &to).is_err(), "a stamp");
    }
}
