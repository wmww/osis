//! Record blobs (spec/wire.md §3, spec/sync-judgement.md §2 Logging certificates): `RecordBlobPlaintext := ["records",
//! [creation+]]`, raw creation records a thing's record chain needs. A record proves itself by its
//! hash (its tid), so a record blob carries no header, signature or commitments.

use crate::cbor::{item, strictly_ascending};
use crate::header::LIMITS;
use crate::Error;
use osis_base::cbor::Item;
use osis_base::{CreationRecord, Value};

const RECORDS_TAG: &str = "records";

/// A record blob's plaintext: `records` ascending by tid, distinct, at least one.
pub fn encode_record_blob(records: &[CreationRecord]) -> Vec<u8> {
    let mut rs: Vec<&CreationRecord> = records.iter().collect();
    rs.sort_by_key(|r| r.tid());
    rs.dedup_by_key(|r| r.tid());
    osis_base::encode(&Value::List(vec![Value::Str(RECORDS_TAG.into()), Value::List(rs.iter().map(|r| r.to_value()).collect())]))
}

/// Reads a record blob's plaintext: at least one record, each a valid creation record,
/// ascending by tid and distinct.
pub fn decode_record_blob(plain: &[u8]) -> Result<Vec<CreationRecord>, Error> {
    let Some([tag, records]) = item::list(Item::parse(plain, &LIMITS)?)?.tuple() else { return Err(Error::Malformed("record blob arity")) };
    if tag.as_str() != Some(RECORDS_TAG) {
        return Err(Error::Malformed("record blob tag"));
    }
    let records = item::list(records)?.map(|r| CreationRecord::from_value(&r.to_value()?).ok_or(Error::Malformed("record blob record"))).collect::<Result<Vec<_>, _>>()?;
    if records.is_empty() || !strictly_ascending(&records, CreationRecord::tid) {
        return Err(Error::Malformed("record blob empty or unsorted"));
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use osis_base::Tid;

    fn rec(n: u8) -> CreationRecord {
        CreationRecord::with_admin(Tid::from_bytes([n; 15]), [n; 32])
    }

    // spec/wire.md §3 (record blob): records round-trip sorted and distinct; an empty blob, a
    // record out of order or twice, or a malformed record is bad input
    #[test]
    fn record_blob_round_trips() {
        let (a, b) = (rec(1), rec(2));
        let blob = encode_record_blob(&[b.clone(), a.clone(), b.clone()]);
        let mut want = vec![a.clone(), b.clone()];
        want.sort_by_key(|r| r.tid());
        assert_eq!(decode_record_blob(&blob).unwrap(), want);
        assert!(decode_record_blob(&encode_record_blob(&[])).is_err());
        let mut bad = want.clone();
        bad.reverse();
        let unsorted = osis_base::encode(&Value::List(vec![Value::Str(RECORDS_TAG.into()), Value::List(bad.iter().map(|r| r.to_value()).collect())]));
        assert!(decode_record_blob(&unsorted).is_err());
        let tagged = osis_base::encode(&Value::List(vec![Value::Str("record".into()), Value::List(want.iter().map(|r| r.to_value()).collect())]));
        assert_eq!(decode_record_blob(&tagged), Err(Error::Malformed("record blob tag")));
        let junk = osis_base::encode(&Value::List(vec![Value::Str(RECORDS_TAG.into()), Value::List(vec![Value::Int(1)])]));
        assert!(decode_record_blob(&junk).is_err());
    }
}
