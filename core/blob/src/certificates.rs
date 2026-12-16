//! Certificate copies with their creation records (spec/wire.md §11.2: an Ended, a Show).

use crate::Error;
use crate::cbor::{records_from, records_value};
use osis_base::{CreationRecord, Value};

/// Certificate copies (`CommitBlobPlaintext` values, spec/wire.md §4) and the raw creation records
/// they need, ascending by tid, distinct: the
/// commits of an Ended or a Show with their evidence.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Certificates {
    pub commits: Vec<Value>,
    pub records: Vec<CreationRecord>,
}

impl Certificates {
    pub fn to_values(&self) -> [Value; 2] {
        [Value::List(self.commits.clone()), records_value(&self.records)]
    }

    /// From the two lists.
    pub fn from_values(commits: &Value, records: &Value) -> Result<Certificates, Error> {
        let (Value::List(commits), Value::List(records)) = (commits, records) else { return Err(Error::Malformed("certificates")) };
        if !commits.iter().all(|c| matches!(c, Value::List(_))) {
            return Err(Error::Malformed("certificate commits"));
        }
        Ok(Certificates { commits: commits.clone(), records: records_from(records)? })
    }

    pub fn is_empty(&self) -> bool {
        self.commits.is_empty() && self.records.is_empty()
    }
}
