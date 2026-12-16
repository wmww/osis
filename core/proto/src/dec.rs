//! Typed reads of decoded CBOR arrays (spec/wire.md §1: exact positions, stated sizes).

use crate::Error;
use osis_base::Value;

/// Positions of one array, read front to back (`tuple`).
pub(crate) struct Fields {
    items: std::vec::IntoIter<Value>,
    what: &'static str,
}

/// Array `v` as `read` reads its positions: all of them, or it is malformed. The one way to read an
/// array's positions, so no layout can leave an item unread.
pub(crate) fn tuple<T>(v: Value, what: &'static str, read: impl FnOnce(&mut Fields) -> Result<T, Error>) -> Result<T, Error> {
    let mut f = Fields { items: list_of(v, what)?.into_iter(), what };
    let out = read(&mut f)?;
    if f.remaining() > 0 {
        return Err(Error::Malformed(what));
    }
    Ok(out)
}

impl Fields {
    pub(crate) fn remaining(&self) -> usize {
        self.items.len()
    }

    pub(crate) fn next(&mut self) -> Result<Value, Error> {
        self.items.next().ok_or(Error::Malformed(self.what))
    }

    pub(crate) fn uint(&mut self) -> Result<u64, Error> {
        uint(self.next()?, self.what)
    }

    pub(crate) fn bool(&mut self) -> Result<bool, Error> {
        match self.next()? {
            Value::Bool(b) => Ok(b),
            _ => Err(Error::Malformed(self.what)),
        }
    }

    pub(crate) fn bytes(&mut self, max: usize) -> Result<Vec<u8>, Error> {
        bytes(self.next()?, max, self.what)
    }

    pub(crate) fn fixed<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        fixed(self.next()?, self.what)
    }

    /// A list of `min..=max` items; `max` past the cap is `Error::Cap`.
    pub(crate) fn list(&mut self, min: usize, max: usize, what: &'static str) -> Result<Vec<Value>, Error> {
        list(self.next()?, min, max, what)
    }

    /// A list (`list`) of arrays read by position (`tuple`).
    pub(crate) fn tuples<T>(&mut self, min: usize, max: usize, what: &'static str, mut read: impl FnMut(&mut Fields) -> Result<T, Error>) -> Result<Vec<T>, Error> {
        self.list(min, max, what)?.into_iter().map(|v| tuple(v, what, &mut read)).collect()
    }

    /// `Opt(X) := [] | [X]`.
    pub(crate) fn opt(&mut self) -> Result<Option<Value>, Error> {
        opt(self.next()?, self.what)
    }
}

fn list_of(v: Value, what: &'static str) -> Result<Vec<Value>, Error> {
    match v {
        Value::List(items) => Ok(items),
        _ => Err(Error::Malformed(what)),
    }
}

pub(crate) fn list(v: Value, min: usize, max: usize, what: &'static str) -> Result<Vec<Value>, Error> {
    let items = list_of(v, what)?;
    if items.len() > max {
        return Err(Error::Cap(what));
    }
    if items.len() < min {
        return Err(Error::Malformed(what));
    }
    Ok(items)
}

pub(crate) fn opt(v: Value, what: &'static str) -> Result<Option<Value>, Error> {
    let mut items = list_of(v, what)?;
    match items.len() {
        0 => Ok(None),
        1 => Ok(items.pop()),
        _ => Err(Error::Malformed(what)),
    }
}

pub(crate) fn uint(v: Value, what: &'static str) -> Result<u64, Error> {
    v.as_uint().ok_or(Error::Malformed(what))
}

pub(crate) fn bytes(v: Value, max: usize, what: &'static str) -> Result<Vec<u8>, Error> {
    match v {
        Value::Bytes(b) if b.len() <= max => Ok(b),
        Value::Bytes(_) => Err(Error::Cap(what)),
        _ => Err(Error::Malformed(what)),
    }
}

pub(crate) fn fixed<const N: usize>(v: Value, what: &'static str) -> Result<[u8; N], Error> {
    v.as_array().ok_or(Error::Malformed(what))
}
