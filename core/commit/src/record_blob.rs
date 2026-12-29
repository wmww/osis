//! Record blobs (spec/wire.md §3): `["record", creation]` of a thing, `["actor", actor_record]` of an actor. A record proves
//! itself by its hash, so its blob carries no header, signature or commitments.

use crate::cbor::item;
use crate::header::LIMITS;
use crate::Error;
use osis_base::cbor::Item;
use osis_base::{ActorRecord, CreationRecord, Value};

const THING: &str = "record";
const ACTOR: &str = "actor";

fn put(tag: &str, record: Value) -> Vec<u8> {
    osis_base::encode(&Value::List(vec![Value::Str(tag.into()), record]))
}

fn read(tag: &str, plain: &[u8]) -> Result<Value, Error> {
    let Some([t, record]) = item::list(Item::parse(plain, &LIMITS)?)?.tuple() else { return Err(Error::Malformed("record blob arity")) };
    if t.as_str() != Some(tag) {
        return Err(Error::Malformed("record blob tag"));
    }
    Ok(record.to_value()?)
}

const BAD: Error = Error::Malformed("record blob record");

/// The plaintext of `record`'s blob.
pub fn encode_record_blob(record: &CreationRecord) -> Vec<u8> {
    put(THING, record.to_value())
}

/// Reads a record blob's plaintext.
pub fn decode_record_blob(plain: &[u8]) -> Result<CreationRecord, Error> {
    CreationRecord::from_value(&read(THING, plain)?).ok_or(BAD)
}

pub fn encode_actor_blob(record: &ActorRecord) -> Vec<u8> {
    put(ACTOR, record.to_value())
}

pub fn decode_actor_blob(plain: &[u8]) -> Result<ActorRecord, Error> {
    ActorRecord::from_value(&read(ACTOR, plain)?).ok_or(BAD)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use osis_base::ActorId;

    // spec/wire.md §3 (record blob): a record round-trips; another tag or a malformed record is bad input
    #[test]
    fn record_blob_round_trips() {
        let r = CreationRecord::new(ActorId::from_bytes([1; 32]), [1; 32]);
        assert_eq!(decode_record_blob(&encode_record_blob(&r)).unwrap(), r);
        assert_eq!(decode_record_blob(&put(ACTOR, r.to_value())), Err(Error::Malformed("record blob tag")));
        assert_eq!(decode_record_blob(&put(THING, Value::Int(1))), Err(BAD));
        assert_eq!(decode_actor_blob(&put(ACTOR, r.to_value())), Err(BAD));
    }
}
