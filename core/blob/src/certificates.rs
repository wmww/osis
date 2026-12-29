//! Certificate copies with the records they need (spec/wire.md §11.2: an Ended, a Show).

use crate::Error;
use osis_base::Value;
use osis_commit::Record;

/// Certificate copies (`CommitBlobPlaintext` values, spec/wire.md §4) of the commits of an Ended or a Show, with their
/// evidence: the records of things and actors, each after those it is judged by; and what the commits link, each a blob of the commit at
/// that place among `commits`, after the one that links it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Certificates {
    pub commits: Vec<Value>,
    pub records: Vec<Record>,
    pub pieces: Vec<(usize, Vec<u8>)>,
}

impl Certificates {
    pub fn to_values(&self) -> [Value; 3] {
        let pieces = self.pieces.iter().map(|(n, b)| Value::List(vec![Value::uint(*n as u64), Value::bytes(b)])).collect();
        let records = self.records.iter().map(|r| Value::Bytes(r.encode())).collect();
        [Value::List(self.commits.clone()), Value::List(records), Value::List(pieces)]
    }

    /// From the three lists.
    pub fn from_values(commits: &Value, records: &Value, pieces: &Value) -> Result<Certificates, Error> {
        let (Value::List(commits), Value::List(records), Value::List(pieces)) = (commits, records, pieces) else { return Err(Error::Malformed("certificates")) };
        if !commits.iter().all(|c| matches!(c, Value::List(_))) {
            return Err(Error::Malformed("certificate commits"));
        }
        let piece = |v: &Value| {
            let Value::List(v) = v else { return None };
            let [n, b] = v.as_slice() else { return None };
            Some((usize::try_from(n.as_uint()?).ok().filter(|n| *n < commits.len())?, b.as_bytes()?.to_vec()))
        };
        let pieces = pieces.iter().map(piece).collect::<Option<_>>().ok_or(Error::Malformed("certificate pieces"))?;
        let records = records.iter().map(|r| r.as_bytes().and_then(|b| Record::decode(b).ok())).collect::<Option<_>>().ok_or(Error::Malformed("certificate records"))?;
        Ok(Certificates { commits: commits.clone(), records, pieces })
    }

    pub fn is_empty(&self) -> bool {
        self.commits.is_empty() && self.records.is_empty()
    }
}
