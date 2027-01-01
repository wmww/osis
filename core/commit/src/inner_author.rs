//! Who made a commit, one step at a time (spec/wire.md §4 Inner author, spec/actors.md §6): beside its author's signatures, those of
//! the actor its writer has its role by on the thing behind the author, sealed for the readers of that thing; and so on in.

use crate::Error;
use crate::cbor::item;
use crate::header::{LIMITS, read_by};
use osis_base::cbor::{Item, put_array, put_bytes};
use osis_base::{ActingKey, SignedBy};
use osis_crypto::{CryptoRng, Domain, DataKey, Signatures, ActingSecrets};

/// One step in from a commit's author, or from the step before.
#[derive(Clone, Copy, Debug)]
pub struct Behind<'a> {
    /// The newest current data key of the thing behind the actor of the step before.
    pub key: &'a DataKey,
    /// The actor by which the writer has its role there.
    pub by: &'a ActingSecrets,
}

/// A step opened. Who signed is not checked yet (`verify`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InnerAuthor {
    pub by: SignedBy,
    signatures: Signatures,
    /// The next step in, sealed under a data key of the thing behind `by`'s actor; none where it has none.
    pub inner: Option<Vec<u8>>,
}

/// What an inner author signs of a commit of `Header::inner_digest` `of`: BLAKE3 of `[of, actor, [key_id+]]`.
fn signs(of: &[u8; 32], by: &SignedBy) -> [u8; 32] {
    let mut out = Vec::new();
    put_array(&mut out, 3);
    put_bytes(&mut out, of);
    put_by(&mut out, by);
    osis_base::hash::hash(&out)
}

/// `actor, [key_id+]`.
fn put_by(out: &mut Vec<u8>, by: &SignedBy) {
    put_bytes(out, by.actor.as_bytes());
    put_array(out, by.keys().len());
    by.keys().iter().for_each(|k| put_bytes(out, &k.0));
}

/// The steps `behind` the author, the outermost first, sealed from the innermost out.
pub(crate) fn seal(of: &[u8; 32], behind: &[Behind], rng: &mut dyn CryptoRng) -> Result<Option<Vec<u8>>, Error> {
    let Some((b, rest)) = behind.split_first() else { return Ok(None) };
    let pt = step(of, b.by, rest, rng)?;
    Ok(Some(osis_crypto::seal_inner_author(of, b.key.secret(), &pt, rng)?))
}

/// The `InnerAuthor` by which `by` signs `of`, those `behind` it sealed within.
pub(crate) fn step(of: &[u8; 32], by: &ActingSecrets, behind: &[Behind], rng: &mut dyn CryptoRng) -> Result<Vec<u8>, Error> {
    let inner = seal(of, behind, rng)?;
    let signatures = by.sign(Domain::InnerAuthor, &signs(of, by.by()), rng)?;
    let mut pt = Vec::new();
    put_array(&mut pt, 4);
    put_by(&mut pt, by.by());
    put_array(&mut pt, signatures.iter().len());
    signatures.iter().for_each(|s| put_bytes(&mut pt, s.as_bytes()));
    put_array(&mut pt, usize::from(inner.is_some()));
    inner.iter().for_each(|i| put_bytes(&mut pt, i));
    Ok(pt)
}

impl InnerAuthor {
    /// Opens a step, `Sigs::inner_author` or the `inner` of the one before, of a commit of `Header::inner_digest` `of`. `None`:
    /// `key` is not the one it is under. An error: no such thing, whatever opens it.
    pub fn open(of: &[u8; 32], sealed: &[u8], key: &DataKey) -> Result<Option<InnerAuthor>, Error> {
        let pt = match osis_crypto::open_inner_author(of, key.secret(), sealed) {
            Ok(pt) => pt,
            Err(osis_crypto::Error::Decrypt) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        InnerAuthor::read(Item::parse(&pt, &LIMITS)?).map(Some)
    }

    pub(crate) fn read(it: Item) -> Result<InnerAuthor, Error> {
        let Some([actor, keys, sigs, inner]) = item::list(it)?.tuple() else { return Err(Error::Malformed("inner author arity")) };
        let bytes = |v: Item| v.as_bytes().map(<[u8]>::to_vec).ok_or(Error::Malformed("inner author"));
        let raw = item::list(sigs)?.iter().map(bytes).collect::<Result<Vec<_>, _>>()?;
        Ok(InnerAuthor { by: read_by(actor, keys)?, signatures: Signatures::from_raw(raw.iter().map(Vec::as_slice))?, inner: item::opt(inner)?.map(bytes).transpose()? })
    }

    /// Whether `by` signed: `keys` are those it names, in its order.
    pub fn verify(&self, of: &[u8; 32], keys: &[ActingKey]) -> Result<(), Error> {
        self.signatures.verify(Domain::InnerAuthor, &signs(of, &self.by), &self.by, keys).map_err(|_| Error::BadSignature)
    }
}
