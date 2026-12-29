//! Records (spec/wire.md §3): what proves itself, by its hash or its actor's keys, and so goes in a blob that carries no header,
//! signature or commitments of its own.

use crate::cbor::item;
use crate::header::LIMITS;
use crate::{Error, SignedSuccession};
use osis_base::cbor::{Item, put_array, put_bytes};
use osis_base::{ActorId, ActorRecord, CreationRecord, SuccessionId, Tid, Value, encode};
use std::sync::Arc;

/// What a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RecordId {
    Thing(Tid),
    Actor(ActorId),
    Succession(SuccessionId),
    /// What that succession tells those behind its actor.
    Told(SuccessionId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    Thing(CreationRecord),
    Actor(ActorRecord),
    /// Whether its signatures are its actor's stands with the keys it names (`SignedSuccession::verify`).
    Succession(Arc<SignedSuccession>),
    /// As it is sealed; whether it is that succession's shows by the hash there (`SignedSuccession::tells`).
    Told(SuccessionId, Arc<[u8]>),
}

impl RecordId {
    /// A tag byte, then the ID it holds: the same for no two.
    pub fn to_bytes(&self) -> Vec<u8> {
        let (tag, id) = match self {
            RecordId::Thing(t) => (0, &t.as_bytes()[..]),
            RecordId::Actor(a) => (1, &a.as_bytes()[..]),
            RecordId::Succession(s) => (2, &s.0[..]),
            RecordId::Told(s) => (3, &s.0[..]),
        };
        [&[tag], id].concat()
    }
}

const BAD: Error = Error::Malformed("record");

impl Record {
    pub fn id(&self) -> RecordId {
        match self {
            Record::Thing(r) => RecordId::Thing(r.tid()),
            Record::Actor(r) => RecordId::Actor(r.id()),
            Record::Succession(s) => RecordId::Succession(s.id()),
            Record::Told(s, _) => RecordId::Told(*s),
        }
    }

    /// The plaintext of its blob: a tag, then what it is.
    pub fn encode(&self) -> Vec<u8> {
        let (mut out, n) = (Vec::new(), if matches!(self, Record::Thing(_) | Record::Actor(_)) { 2 } else { 3 });
        put_array(&mut out, n);
        let tag = |out: &mut Vec<u8>, t: &str| out.extend(encode(&Value::Str(t.into())));
        match self {
            Record::Thing(r) => {
                tag(&mut out, "record");
                out.extend(encode(&r.to_value()));
            }
            Record::Actor(r) => {
                tag(&mut out, "actor");
                out.extend(encode(&r.to_value()));
            }
            Record::Succession(s) => {
                tag(&mut out, "succession");
                out.extend(s.body.encode());
                out.extend(encode(&s.signatures.to_value()));
            }
            Record::Told(s, sealed) => {
                tag(&mut out, "told");
                put_bytes(&mut out, &s.0);
                put_bytes(&mut out, sealed);
            }
        }
        out
    }

    /// Whether `plain` is a record's plaintext, one this build knows or not.
    pub fn is(plain: &[u8]) -> bool {
        Item::parse(plain, &LIMITS).ok().and_then(|it| item::list(it).ok()).and_then(|l| l.iter().next()).is_some_and(|t| t.as_str().is_some())
    }

    /// Reads that plaintext.
    pub fn decode(plain: &[u8]) -> Result<Record, Error> {
        let l = item::list(Item::parse(plain, &LIMITS)?)?;
        if let Some([tag, record]) = l.tuple() {
            return match tag.as_str() {
                Some("record") => CreationRecord::from_value(&record.to_value()?).map(Record::Thing).ok_or(BAD),
                Some("actor") => ActorRecord::from_value(&record.to_value()?).map(Record::Actor).ok_or(BAD),
                _ => Err(BAD),
            };
        }
        let Some([tag, a, b]) = l.tuple() else { return Err(BAD) };
        match tag.as_str() {
            Some("succession") => Ok(Record::Succession(Arc::new(SignedSuccession::read(a, b)?))),
            Some("told") => Ok(Record::Told(SuccessionId(item::bytes(a)?), b.as_bytes().ok_or(BAD)?.into())),
            _ => Err(BAD),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    // spec/wire.md §3 (record blob): a record round-trips; another tag or a malformed record is bad input
    #[test]
    fn record_blob_round_trips() {
        let r = CreationRecord::new(ActorId::from_bytes([1; 32]), [1; 32]);
        for x in [Record::Thing(r.clone()), Record::Told(SuccessionId([3; 32]), vec![4; 40].into())] {
            assert_eq!(Record::decode(&x.encode()).unwrap(), x);
            assert!(Record::is(&x.encode()));
        }
        let put = |tag: &str, v: Value| encode(&Value::List(vec![Value::Str(tag.into()), v]));
        for bad in [put("actor", r.to_value()), put("other", r.to_value()), put("record", Value::Int(1)), put("told", Value::Int(1))] {
            assert_eq!(Record::decode(&bad), Err(BAD));
        }
    }
}
