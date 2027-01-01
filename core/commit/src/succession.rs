//! Successions (spec/actors.md §2, spec/wire.md §4 Successions): an actor's keys replaced, signed by itself. What a succession gives
//! and names is in the clear; what those behind the actor alone are told goes beside it, sealed, and it stands without.

use crate::Error;
use crate::cbor::item;
use crate::header::{LIMITS, read_by};
use crate::inner_author::{Behind, InnerAuthor, step};
use osis_base::cbor::{Item, put_array, put_bytes, put_uint};
use osis_base::format::FORMAT_VERSION;
use osis_base::{ActorId, ActingKey, Gives, SignedBy, SuccessionId, Ts, encode};
use osis_crypto::{ActingSecrets, CryptoRng, Domain, DataKey, Signatures};
use osis_schema::Codec;
use osis_schema::core_types::SuccessionTold;
use std::collections::BTreeSet;
use std::sync::Arc;

/// What an actor signs to replace keys of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succession {
    /// The actor, and the keys of it that sign.
    pub by: SignedBy,
    /// The sets it replaces; ascending, distinct, not empty.
    pub names: Vec<SuccessionId>,
    /// Those of them it does not go on from; as ascending, and not all.
    pub puts_out: Vec<SuccessionId>,
    pub gives: Gives,
    pub ts: Ts,
    /// The hash of what it tells, sealed; none where its writer tells nothing.
    pub told: Option<[u8; 32]>,
}

impl Succession {
    /// `[version, actor, [key_id+], [name+], [name*], gives, ts, Opt(told)]`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_array(&mut out, 8);
        put_uint(&mut out, FORMAT_VERSION);
        self.by.to_values().iter().for_each(|v| out.extend(encode(v)));
        for l in [&self.names, &self.puts_out] {
            put_array(&mut out, l.len());
            l.iter().for_each(|n| put_bytes(&mut out, &n.0));
        }
        out.extend(encode(&self.gives.to_value()));
        put_uint(&mut out, self.ts.to_u64());
        put_array(&mut out, usize::from(self.told.is_some()));
        self.told.iter().for_each(|h| put_bytes(&mut out, h));
        out
    }

    pub fn id(&self) -> SuccessionId {
        SuccessionId(osis_base::hash::hash(&self.encode()))
    }

    fn read(it: Item) -> Result<Succession, Error> {
        let bad = Error::Malformed("succession");
        let Some([version, actor, keys, names, puts_out, gives, ts, told]) = item::list(it)?.tuple() else { return Err(bad) };
        if item::uint(version)? != FORMAT_VERSION {
            return Err(Error::Malformed("succession version"));
        }
        let list = |it| item::list(it)?.iter().map(|n| item::bytes(n).map(SuccessionId)).collect::<Result<Vec<_>, Error>>();
        let (names, puts_out) = (list(names)?, list(puts_out)?);
        let sorted = |l: &[SuccessionId]| l.is_sorted_by(|a, b| a < b);
        if !sorted(&names) || !sorted(&puts_out) || puts_out.len() >= names.len() || puts_out.iter().any(|n| names.binary_search(n).is_err()) {
            return Err(Error::Malformed("the names of a succession"));
        }
        Ok(Succession {
            by: read_by(actor, keys)?,
            names,
            puts_out,
            gives: Gives::from_value(&gives.to_value()?).ok_or(Error::Malformed("the keys of a succession"))?,
            ts: Ts::from_u64(item::uint(ts)?).ok_or(Error::Malformed("ts"))?,
            told: item::opt(told)?.map(item::bytes).transpose()?,
        })
    }
}

/// A succession with its signatures. What it tells those behind the actor goes beside it (`Record::Told`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedSuccession {
    pub body: Succession,
    pub signatures: Signatures,
}

/// What a succession tells, sealed.
pub type SealedTold = Arc<[u8]>;

/// What a succession tells, opened. Who signed is not checked yet (`InnerAuthor::verify`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedTold {
    pub inner_author: InnerAuthor,
    /// What the inner authors sign.
    pub digest: [u8; 32],
    pub told: SuccessionTold,
}

/// What to tell those behind the actor.
#[derive(Clone, Copy, Debug)]
pub struct Tell<'a> {
    /// The data key of the thing behind the actor it is sealed under.
    pub key: &'a DataKey,
    /// Who makes the succession: the actor by which it has its role there, then those behind that one.
    pub by: &'a ActingSecrets,
    pub behind: &'a [Behind<'a>],
    pub told: &'a SuccessionTold,
}

/// What the inner authors of `body` sign, telling `told`: BLAKE3 of `[body without its told, told]`.
fn digest(body: &Succession, told: &[u8]) -> [u8; 32] {
    let mut out = Vec::new();
    put_array(&mut out, 2);
    out.extend(Succession { told: None, ..body.clone() }.encode());
    out.extend(told);
    osis_base::hash::hash(&out)
}

impl SignedSuccession {
    /// Signs a succession of `by`'s actor, of `names` but for going on from `puts_out`, with what it tells, sealed. `TooLarge` where it tells more than fits (`osis_crypto::seal_told`).
    pub fn make(by: &ActingSecrets, names: impl IntoIterator<Item = SuccessionId>, puts_out: impl IntoIterator<Item = SuccessionId>, gives: Gives, ts: Ts, tell: Option<Tell>, rng: &mut dyn CryptoRng) -> Result<(SignedSuccession, Option<SealedTold>), Error> {
        let (names, puts_out) = (names.into_iter().collect::<BTreeSet<_>>(), puts_out.into_iter().collect::<BTreeSet<_>>());
        let mut body = Succession { by: by.by().clone(), names: names.into_iter().collect(), puts_out: puts_out.into_iter().collect(), gives, ts, told: None };
        let mut told: Option<SealedTold> = None;
        if let Some(t) = tell {
            let bytes = encode(&t.told.to_value());
            let mut pt = Vec::new();
            put_array(&mut pt, 2);
            pt.extend(step(&digest(&body, &bytes), t.by, t.behind, rng)?);
            pt.extend(bytes);
            told = Some(osis_crypto::seal_told(&by.by().actor, t.key.secret(), &pt, rng)?.into());
            body.told = told.as_ref().map(|b| osis_base::hash::hash(b));
        }
        let signatures = by.sign(Domain::Succession, &body.id().0, rng)?;
        // (a faulty signature never leaves its writer, as a commit's)
        osis_base::costs::paused(|| by.verify(Domain::Succession, &body.id().0, &signatures)).map_err(|_| Error::Build("a succession's signature that does not verify"))?;
        Ok((SignedSuccession { body, signatures }, told))
    }

    pub fn id(&self) -> SuccessionId {
        self.body.id()
    }
    pub fn actor(&self) -> ActorId {
        self.body.by.actor
    }

    /// Whether the keys it names signed it: `keys` are those, in its order.
    pub fn verify(&self, keys: &[ActingKey]) -> Result<(), Error> {
        self.signatures.verify(Domain::Succession, &self.body.id().0, &self.body.by, keys).map_err(|_| Error::BadSignature)
    }

    /// Whether `sealed` is what it tells.
    pub fn tells(&self, sealed: &[u8]) -> bool {
        self.body.told == Some(osis_base::hash::hash(sealed))
    }

    /// Opens `sealed`, what it tells. `None`: `key` is not the one it is under. An error: no such thing, whatever opens it.
    pub fn open_told(&self, sealed: &[u8], key: &DataKey) -> Result<Option<OpenedTold>, Error> {
        let pt = match osis_crypto::open_told(&self.actor(), key.secret(), sealed) {
            Ok(pt) => pt,
            Err(osis_crypto::Error::Decrypt) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let bad = Error::Malformed("what a succession tells");
        let Some([inner, told]) = item::list(Item::parse(&pt, &LIMITS)?)?.tuple() else { return Err(bad) };
        let (inner_author, told) = (InnerAuthor::read(inner)?, SuccessionTold::from_value(&told.to_value()?).map_err(|_| bad)?);
        Ok(Some(OpenedTold { inner_author, digest: digest(&self.body, &encode(&told.to_value())), told }))
    }

    /// From its body and signatures as they stand in its record. Bad input among others: a signature short.
    pub(crate) fn read(body: Item, sigs: Item) -> Result<SignedSuccession, Error> {
        let body = Succession::read(body)?;
        let signatures = Signatures::from_value(&sigs.to_value()?).filter(|s| s.iter().len() == body.by.keys().len()).ok_or(Error::Malformed("the signatures of a succession"))?;
        Ok(SignedSuccession { body, signatures })
    }
}
