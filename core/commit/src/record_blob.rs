//! Record blobs (spec/wire.md §3): `RecordBlobPlaintext := ["record", creation]`. A record proves
//! itself by its hash (its tid), so its blob carries no header, signature or commitments.

use crate::cbor::item;
use crate::header::LIMITS;
use crate::Error;
use osis_base::cbor::Item;
use osis_base::{CreationRecord, Value};

const TAG: &str = "record";

/// The plaintext of `record`'s blob.
pub fn encode_record_blob(record: &CreationRecord) -> Vec<u8> {
    osis_base::encode(&Value::List(vec![Value::Str(TAG.into()), record.to_value()]))
}

/// Reads a record blob's plaintext.
pub fn decode_record_blob(plain: &[u8]) -> Result<CreationRecord, Error> {
    let Some([tag, record]) = item::list(Item::parse(plain, &LIMITS)?)?.tuple() else { return Err(Error::Malformed("record blob arity")) };
    if tag.as_str() != Some(TAG) {
        return Err(Error::Malformed("record blob tag"));
    }
    CreationRecord::from_value(&record.to_value()?).ok_or(Error::Malformed("record blob record"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use osis_base::Tid;

    // spec/wire.md §3 (record blob): a record round-trips; another tag or a malformed record is bad input
    #[test]
    fn record_blob_round_trips() {
        let r = CreationRecord::with_admin(Tid::from_bytes([1; 15]), [1; 32]);
        assert_eq!(decode_record_blob(&encode_record_blob(&r)).unwrap(), r);
        let bad = |tag: &str, v: Value| decode_record_blob(&osis_base::encode(&Value::List(vec![Value::Str(tag.into()), v])));
        assert_eq!(bad("records", r.to_value()), Err(Error::Malformed("record blob tag")));
        assert_eq!(bad(TAG, Value::Int(1)), Err(Error::Malformed("record blob record")));
    }
}
