//! Successions (spec/actors.md §2, spec/wire.md §4 Successions): an actor's keys replaced, signed by itself. What a succession gives
//! and names is in the clear; what those behind the actor alone are told goes beside it, sealed, and it stands without.

use crate::Error;
use crate::cbor::item;
use crate::header::{LIMITS, read_by};
use crate::inner_author::{Behind, InnerAuthor, step};
use osis_base::cbor::{Item, put_array, put_bytes, put_uint};
use osis_base::format::FORMAT_VERSION;
use osis_base::{ActorId, ActorKey, LevelKeys, SignedBy, SuccessionId, Ts, Value, ValueMap, encode};
use osis_crypto::{ActingKeys, CryptoRng, Domain, ReadKey, Signatures};
use osis_schema::Codec;
use osis_schema::core_types::SuccessionTold;
use std::collections::BTreeSet;
use std::sync::Arc;

const TAG: &str = "succession";

/// What a succession gives its actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gives {
    /// A whole set, signed for with admin keys.
    Whole(LevelKeys),
    /// The keys for write and read, signed for with write keys; `read` `None`: that for write.
    Lower { write: ActorKey, read: Option<ActorKey> },
    /// None: the actor is closed, signed for with admin keys.
    Nothing,
}

impl Gives {
    /// Its keys, the highest first.
    pub fn keys(&self) -> Vec<&ActorKey> {
        let (admin, write, read) = self.levels();
        [admin, write, read].into_iter().flatten().collect()
    }
    fn levels(&self) -> (Option<&ActorKey>, Option<&ActorKey>, Option<&ActorKey>) {
        match self {
            Gives::Whole(LevelKeys { admin, write, read }) => (Some(admin), write.as_ref(), read.as_ref()),
            Gives::Lower { write, read } => (None, Some(write), read.as_ref()),
            Gives::Nothing => (None, None, None),
        }
    }
    fn to_value(&self) -> Value {
        let (admin, write, read) = self.levels();
        let m: ValueMap = [admin, write, read].into_iter().zip(0..).filter_map(|(k, f)| Some((Value::Int(f), k?.to_value()))).collect();
        Value::Map(m)
    }
    /// `None`, bad input: a key for read alone, one key twice, another field.
    fn from_value(v: &Value) -> Option<Gives> {
        let Value::Map(m) = v else { return None };
        let key = |f: i64| m.get(&Value::Int(f)).map(|k| ActorKey::from_value(k).ok_or(())).transpose().ok();
        let given = match (key(0)?, key(1)?, key(2)?) {
            (Some(admin), write, read) => Gives::Whole(LevelKeys { admin, write, read }),
            (None, Some(write), read) => Gives::Lower { write, read },
            (None, None, None) => Gives::Nothing,
            (None, None, Some(_)) => return None,
        };
        let distinct = given.keys().into_iter().collect::<BTreeSet<_>>().len();
        (distinct == m.len()).then_some(given)
    }
}

/// What an actor signs to replace keys of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Succession {
    /// The actor, and the keys of it that sign.
    pub by: SignedBy,
    /// The sets it replaces, and of a whole one the lower successions it takes in; ascending, distinct, not empty.
    pub names: Vec<SuccessionId>,
    pub gives: Gives,
    pub ts: Ts,
    /// The hash of `SignedSuccession::told`; none where its writer tells nothing.
    pub told: Option<[u8; 32]>,
}

impl Succession {
    /// `[version, actor, [key_id+], [name+], gives, ts, Opt(told)]`.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_array(&mut out, 7);
        put_uint(&mut out, FORMAT_VERSION);
        self.by.to_values().iter().for_each(|v| out.extend(encode(v)));
        put_array(&mut out, self.names.len());
        self.names.iter().for_each(|n| put_bytes(&mut out, &n.0));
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
        let Some([version, actor, keys, names, gives, ts, told]) = item::list(it)?.tuple() else { return Err(bad) };
        if item::uint(version)? != FORMAT_VERSION {
            return Err(Error::Malformed("succession version"));
        }
        let names = item::list(names)?.iter().map(|n| item::bytes(n).map(SuccessionId)).collect::<Result<Vec<_>, _>>()?;
        if names.is_empty() || !names.is_sorted_by(|a, b| a < b) {
            return Err(Error::Malformed("the names of a succession"));
        }
        Ok(Succession {
            by: read_by(actor, keys)?,
            names,
            gives: Gives::from_value(&gives.to_value()?).ok_or(Error::Malformed("the keys of a succession"))?,
            ts: Ts::from_u64(item::uint(ts)?).ok_or(Error::Malformed("ts"))?,
            told: item::opt(told)?.map(item::bytes).transpose()?,
        })
    }
}

/// A succession with its signatures, and what goes beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedSuccession {
    pub body: Succession,
    pub signatures: Signatures,
    /// What those behind the actor alone open; left out where it is not held.
    pub told: Option<Arc<[u8]>>,
}

/// `SignedSuccession::told` opened. Who signed is not checked yet (`InnerAuthor::verify`).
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
    /// The read key of the thing behind the actor it is sealed under.
    pub key: &'a ReadKey,
    /// Who makes the succession: the actor by which it has its role there, then those behind that one.
    pub by: &'a ActingKeys,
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
    /// Signs a succession of `by`'s actor. `TooLarge` where it tells more than fits (`osis_crypto::told_len`).
    pub fn make(by: &ActingKeys, names: impl IntoIterator<Item = SuccessionId>, gives: Gives, ts: Ts, tell: Option<Tell>, rng: &mut dyn CryptoRng) -> Result<SignedSuccession, Error> {
        let names: Vec<SuccessionId> = names.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
        let mut body = Succession { by: by.by().clone(), names, gives, ts, told: None };
        let mut told: Option<Arc<[u8]>> = None;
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
        Ok(SignedSuccession { body, signatures, told })
    }

    pub fn actor(&self) -> ActorId {
        self.body.by.actor
    }

    /// Whether the keys it names signed it: `keys` are those, in its order.
    pub fn verify(&self, keys: &[ActorKey]) -> Result<(), Error> {
        self.signatures.verify(Domain::Succession, &self.body.id().0, &self.body.by, keys).map_err(|_| Error::BadSignature)
    }

    /// Opens what it tells. `None`: it is not here, or `key` is not the one it is under. An error: no such thing, whatever opens it.
    pub fn open_told(&self, key: &ReadKey) -> Result<Option<OpenedTold>, Error> {
        let Some(sealed) = &self.told else { return Ok(None) };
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

    /// The plaintext of its blob: `["succession", body, [sig+], Opt(told)]`.
    pub fn encode_blob(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_array(&mut out, 4);
        out.extend(encode(&Value::Str(TAG.into())));
        out.extend(self.body.encode());
        out.extend(encode(&self.signatures.to_value()));
        put_array(&mut out, usize::from(self.told.is_some()));
        self.told.iter().for_each(|t| put_bytes(&mut out, t));
        out
    }

    /// Reads that plaintext. Bad input among others: a signature short, or a `told` whose hash the body does not hold.
    pub fn decode_blob(plain: &[u8]) -> Result<SignedSuccession, Error> {
        let Some([tag, body, sigs, told]) = item::list(Item::parse(plain, &LIMITS)?)?.tuple() else { return Err(Error::Malformed("succession blob arity")) };
        if tag.as_str() != Some(TAG) {
            return Err(Error::Malformed("succession blob tag"));
        }
        let body = Succession::read(body)?;
        let signatures = Signatures::from_value(&sigs.to_value()?).filter(|s| s.iter().len() == body.by.keys().len()).ok_or(Error::Malformed("the signatures of a succession"))?;
        let told: Option<Arc<[u8]>> = item::opt(told)?.map(|t| t.as_bytes().map(Arc::from).ok_or(Error::Malformed("what a succession tells"))).transpose()?;
        if told.as_ref().is_some_and(|t| Some(osis_base::hash::hash(t)) != body.told) {
            return Err(Error::Malformed("told other than the succession says"));
        }
        Ok(SignedSuccession { body, signatures, told })
    }
}
