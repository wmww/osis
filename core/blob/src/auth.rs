//! Signatures of unit operations and their checks at a node that cannot read the unit
//! (spec/sync-store.md §6, spec/wire.md §9, §11.2): stamps, deposits, deletes.

use crate::cbor::get_bytes;
use crate::head::Head;
use crate::Error;
use osis_base::cbor::encode;
use crate::UnitName;
use osis_base::{BlobId, Value};
use osis_crypto::{Domain, RoleKey, Signature, SigningSecret, VerifyingKey};

/// Digest of a stamp, deposit or publish authorization: BLAKE3 of canonical
/// `[unit, blob_id, wrap]`.
pub fn entry_digest(unit: &UnitName, blob: &BlobId, wrap: &[u8]) -> [u8; 32] {
    osis_base::hash::hash(&encode(&Value::List(vec![Value::bytes(&unit.0), Value::bytes(&blob.0), Value::bytes(wrap)])))
}

/// A stamp: the unit write key's signature under `"osis v1 stamp"`, or `"osis v1 role
/// entry"` for an entry deletes are judged by (`role`: a role commit or a request).
pub fn sign_stamp(write: &SigningSecret, unit: &UnitName, blob: &BlobId, wrap: &[u8], role: bool) -> Signature {
    write.sign(entry_domain(Domain::Stamp, role), &entry_digest(unit, blob, wrap))
}

/// Which domain a good stamp or deposit signature verified under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signed {
    /// `"osis v1 stamp"` or `"osis v1 deposit"`.
    Plain,
    /// `"osis v1 role entry"`: an entry deletes are judged by.
    RoleEntry,
}

/// Checks a stamp against the head's write key, under either domain; an altered wrap fails.
pub fn verify_stamp(head_write: &VerifyingKey, unit: &UnitName, blob: &BlobId, wrap: &[u8], stamp: &Signature) -> Result<Signed, Error> {
    verify_entry(head_write, Domain::Stamp, &entry_digest(unit, blob, wrap), stamp).ok_or(Error::Verify("stamp"))
}

/// Which domain of an entry's signature verifies.
fn verify_entry(key: &VerifyingKey, plain: Domain, d: &[u8; 32], sig: &Signature) -> Option<Signed> {
    if key.verify(plain, d, sig).is_ok() {
        return Some(Signed::Plain);
    }
    key.verify(Domain::RoleEntry, d, sig).is_ok().then_some(Signed::RoleEntry)
}

/// A deposit signature by the deposit key under `"osis v1 deposit"`, or `"osis v1 role entry"`
/// for a request (`role`).
pub fn sign_deposit(deposit: &SigningSecret, unit: &UnitName, blob: &BlobId, wrap: &[u8], role: bool) -> Signature {
    deposit.sign(entry_domain(Domain::Deposit, role), &entry_digest(unit, blob, wrap))
}

/// Checks a deposit's signature against the head's deposit key, under either domain; an
/// altered wrap fails.
pub fn verify_deposit(head_deposit: &VerifyingKey, unit: &UnitName, blob: &BlobId, wrap: &[u8], sig: &Signature) -> Result<Signed, Error> {
    verify_entry(head_deposit, Domain::Deposit, &entry_digest(unit, blob, wrap), sig).ok_or(Error::Verify("deposit"))
}

/// The signing domain of an entry's stamp or deposit signature (`plain`: `Stamp` or
/// `Deposit`): `RoleEntry` for one deletes are judged by.
fn entry_domain(plain: Domain, role: bool) -> Domain {
    if role { Domain::RoleEntry } else { plain }
}

/// A delete item `[blob_id, Opt(salt), sig]` (spec/wire.md §11.2): a head write key's signature.
/// `salt`: a piece's delete names the piece salt its thing gives it, and is taken only for a blob
/// whose prefix bears it (spec/sync-store.md §6 Delete).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeleteItem {
    pub blob: BlobId,
    pub salt: Option<[u8; 16]>,
    pub sig: Signature,
}

/// Digest of a delete: BLAKE3 of canonical `[unit, blob_id, Opt(salt)]` (spec/wire.md §11.2 Delete).
pub fn delete_digest(unit: &UnitName, blob: &BlobId, salt: Option<&[u8; 16]>) -> [u8; 32] {
    osis_base::hash::hash(&encode(&Value::List(vec![Value::bytes(&unit.0), Value::bytes(&blob.0), opt_salt(salt)])))
}

fn opt_salt(salt: Option<&[u8; 16]>) -> Value {
    Value::List(salt.map(|s| Value::bytes(s)).into_iter().collect())
}

impl DeleteItem {
    /// Signed by a write key of the unit's thing (spec/sync-store.md §6 Delete).
    pub fn sign(write: &SigningSecret, unit: &UnitName, blob: BlobId, salt: Option<[u8; 16]>) -> DeleteItem {
        DeleteItem { blob, salt, sig: write.sign(Domain::Delete, &delete_digest(unit, &blob, salt.as_ref())) }
    }

    /// The check at a node that cannot read the unit: the signature verifies under a write key
    /// of its head (spec/sync-store.md §6). `unit`: the unit it is under, whose thing's head
    /// `head` is.
    pub fn verify(&self, unit: &UnitName, head: &Head) -> Result<(), Error> {
        self.signing_key(unit, head).map(drop)
    }

    /// The head write key its signature verifies under (`verify`).
    pub fn signing_key<'h>(&self, unit: &UnitName, head: &'h Head) -> Result<&'h VerifyingKey, Error> {
        let d = delete_digest(unit, &self.blob, self.salt.as_ref());
        head.keys(RoleKey::Write).into_iter().find(|k| k.verify(Domain::Delete, &d, &self.sig).is_ok()).ok_or(Error::Verify("delete signature"))
    }

    /// Whether the item applies to blob bytes `blob`: it names no salt, or `blob`'s prefix bears
    /// the salt it names.
    pub fn bears(&self, blob: &[u8]) -> bool {
        self.salt.is_none_or(|s| crate::prefix_salt(blob) == Some(s))
    }

    pub fn to_value(&self) -> Value {
        Value::List(vec![Value::bytes(&self.blob.0), opt_salt(self.salt.as_ref()), Value::bytes(&self.sig.0)])
    }

    pub fn from_value(v: &Value) -> Result<DeleteItem, Error> {
        let Value::List(items) = v else { return Err(Error::Malformed("delete item")) };
        let [blob, salt, sig] = items.as_slice() else { return Err(Error::Malformed("delete item")) };
        let salt = match salt {
            Value::List(x) => match x.as_slice() {
                [] => None,
                [s] => Some(get_bytes(s, "delete salt")?),
                _ => return Err(Error::Malformed("delete salt")),
            },
            _ => return Err(Error::Malformed("delete salt")),
        };
        Ok(DeleteItem { blob: BlobId(get_bytes(blob, "delete blob")?), salt, sig: Signature(get_bytes(sig, "delete signature")?) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::head::tests::Secrets;
    use osis_crypto::{Secret32, role_key};

    // spec/sync-store.md §6, spec/wire.md §11.2: stamps and deposits verify
    // under their own key and domain only.
    #[test]
    fn entry_signatures() {
        let g = Secrets::new(30);
        let s0 = g.head();
        let (l, b, w) = (crate::Unit::thing(s0.unit_tid).name(), BlobId([1; 32]), [2u8; 49]);
        let write = role_key(RoleKey::Write, &g.write);
        let stamp = sign_stamp(&write, &l, &b, &w, false);
        assert_eq!(verify_stamp(&s0.write[0], &l, &b, &w, &stamp).unwrap(), Signed::Plain);
        assert_eq!(verify_stamp(&s0.write[0], &l, &b, &w, &sign_stamp(&write, &l, &b, &w, true)).unwrap(), Signed::RoleEntry, "a role entry's stamp says so");
        assert!(verify_stamp(s0.keys(RoleKey::Sync)[0], &l, &b, &w, &stamp).is_err());
        let mut altered = w;
        altered[48] ^= 1;
        assert!(verify_stamp(&s0.write[0], &l, &b, &altered, &stamp).is_err(), "a stamp binds the wrap");
        let digest = entry_digest(&l, &b, &w);
        assert!(s0.write[0].verify(Domain::Deposit, &digest, &stamp).is_err());
        let dep = role_key(RoleKey::Deposit, &g.sync);
        s0.keys(RoleKey::Deposit)[0].verify(Domain::Deposit, &digest, &sign_deposit(&dep, &l, &b, &w, false)).unwrap();
    }

    // spec/sync-store.md §6 Delete, spec/wire.md §11.2: a Delete item verifies only under a head
    // write key, bound to its unit, blob and salt; a write key the head does not hold (a writer whose
    // lowering rotated write), the sync key and the deposit key fail; layouts round trip.
    #[test]
    fn deletes() {
        let g = Secrets::new(40);
        let s0 = g.head();
        let l = crate::Unit::thing(s0.unit_tid).name();
        let b = BlobId([9; 32]);
        let write = role_key(RoleKey::Write, &g.write);
        let item = DeleteItem::sign(&write, &l, b, None);
        item.verify(&l, &s0).unwrap();
        let old = role_key(RoleKey::Write, &Secret32::from_bytes([3; 32]));
        assert!(DeleteItem::sign(&old, &l, b, None).verify(&l, &s0).is_err(), "a write key not of the head");
        assert!(DeleteItem::sign(&role_key(RoleKey::Sync, &g.sync), &l, b, None).verify(&l, &s0).is_err());
        assert!(DeleteItem::sign(&role_key(RoleKey::Deposit, &g.sync), &l, b, None).verify(&l, &s0).is_err());
        assert!(DeleteItem { blob: BlobId([8; 32]), ..item.clone() }.verify(&l, &s0).is_err(), "bound to its blob");
        assert!(item.verify(&crate::Unit::thing(osis_base::Tid::from_bytes([7; 15])).name(), &s0).is_err(), "bound to its unit");
        assert!(write.verifying_key().verify(Domain::Stamp, &delete_digest(&l, &b, None), &item.sig).is_err(), "under its own domain");
        assert_eq!(DeleteItem::from_value(&item.to_value()).unwrap(), item);
        let salted = DeleteItem::sign(&write, &l, b, Some([5; 16]));
        salted.verify(&l, &s0).unwrap();
        assert!(DeleteItem { salt: Some([6; 16]), ..salted.clone() }.verify(&l, &s0).is_err(), "bound to its salt");
        assert!(DeleteItem { salt: None, ..salted.clone() }.verify(&l, &s0).is_err(), "bound to naming a salt");
        assert_eq!(DeleteItem::from_value(&salted.to_value()).unwrap(), salted);
        let Value::List(mut x) = item.to_value() else { unreachable!() };
        x.push(Value::List(vec![]));
        assert!(DeleteItem::from_value(&Value::List(x)).is_err());
    }
}
