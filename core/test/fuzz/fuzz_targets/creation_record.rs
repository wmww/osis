//! Records read (spec/wire.md §3): never panics; an accepted one, a thing's creation record or any that a record blob holds,
//! writes to the same bytes, and a thing's tid is the BLAKE3 prefix of its record's.
#![no_main]

use libfuzzer_sys::fuzz_target;
use osis_base::{CreationRecord, Limits, decode, encode, hash};
use osis_commit::Record;

fuzz_target!(|data: &[u8]| {
    if let Ok(r) = Record::decode(data) {
        assert_eq!(r.encode(), data);
    }
    let Ok(v) = decode(data, &Limits::DEFAULT) else { return };
    if let Some(r) = CreationRecord::from_value(&v) {
        assert_eq!(r.to_value(), v);
        assert_eq!(&hash::hash(&encode(&v))[..24], r.tid().as_bytes());
    }
});
