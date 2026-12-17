//! How the engine's stored rows are made of values (`Rec`): the canonical bytes (spec/wire.md §1)
//! of a list of fields (`rec!`), a list of items, or an id's bytes.

use super::records;
use crate::error::{Error, Result};
use osis_base::{BlobId, CommitId, Role, Tid, Time, Ts, Value};
use osis_crdt::Dot;
use osis_schema::Codec;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// A key or value of a stored row.
pub trait Rec: Sized {
    fn to(&self) -> Value;
    fn from(v: &Value) -> Option<Self>;
}

/// `Rec` for a struct, the list of its fields in the order given.
macro_rules! rec {
    ($t:ident { $($f:ident),* $(,)? }) => {
        impl $crate::engine::rec::Rec for $t {
            fn to(&self) -> osis_base::Value {
                osis_base::Value::List(vec![$($crate::engine::rec::Rec::to(&self.$f)),*])
            }
            fn from(v: &osis_base::Value) -> Option<Self> {
                let osis_base::Value::List(x) = v else { return None };
                let mut x = x.iter();
                let out = $t { $($f: $crate::engine::rec::Rec::from(x.next()?)?),* };
                x.next().is_none().then_some(out)
            }
        }
    };
}
pub(crate) use rec;

/// `Rec` for a type that is its bytes.
macro_rules! bytes {
    ($($t:ty: $to:expr, $from:expr;)*) => {
        $(impl Rec for $t {
            fn to(&self) -> Value {
                let to: fn(&$t) -> Vec<u8> = $to;
                Value::Bytes(to(self))
            }
            fn from(v: &Value) -> Option<Self> {
                let from: fn(&[u8]) -> Option<$t> = $from;
                let Value::Bytes(b) = v else { return None };
                from(b)
            }
        })*
    };
}
bytes! {
    CommitId: |c| c.0.to_vec(), |b| Some(CommitId(b.try_into().ok()?));
    osis_base::KeyId: |k| k.0.to_vec(), |b| Some(osis_base::KeyId(b.try_into().ok()?));
    BlobId: |c| c.0.to_vec(), |b| Some(BlobId(b.try_into().ok()?));
    Tid: |t| t.as_bytes().to_vec(), |b| Some(Tid::from_bytes(b.try_into().ok()?));
    crate::sync::Unit: |s| s.to_bytes().to_vec(), crate::sync::Unit::from_bytes;
    osis_crypto::Secret32: |k| k.expose().to_vec(), |b| Some(osis_crypto::Secret32::from_bytes(b.try_into().ok()?));
}

impl<const N: usize> Rec for [u8; N] {
    fn to(&self) -> Value {
        Value::bytes(self)
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bytes(b) => b.as_slice().try_into().ok(),
            _ => None,
        }
    }
}

/// `Rec` for an unsigned integer.
macro_rules! uint {
    ($($t:ty),*) => {
        $(impl Rec for $t {
            fn to(&self) -> Value {
                Value::uint(*self as u64)
            }
            fn from(v: &Value) -> Option<Self> {
                match v {
                    Value::Int(i) => <$t>::try_from(*i).ok(),
                    _ => None,
                }
            }
        })*
    };
}
uint!(u32, usize);

/// Eight bytes whatever the count: a row's length tells nothing of how much was counted.
impl Rec for u64 {
    fn to(&self) -> Value {
        Value::bytes(&self.to_be_bytes())
    }
    fn from(v: &Value) -> Option<Self> {
        Rec::from(v).map(u64::from_be_bytes)
    }
}

/// `Rec` for a tuple, the list of its items.
macro_rules! tuple {
    ($($t:ident $i:tt),*) => {
        impl<$($t: Rec),*> Rec for ($($t,)*) {
            fn to(&self) -> Value {
                Value::List(vec![$(self.$i.to()),*])
            }
            fn from(v: &Value) -> Option<Self> {
                let Value::List(x) = v else { return None };
                let mut x = x.iter();
                let out = ($($t::from(x.next()?)?,)*);
                x.next().is_none().then_some(out)
            }
        }
    };
}
tuple!(A 0, B 1);
tuple!(A 0, B 1, C 2);
tuple!(A 0, B 1, C 2, D 3);
tuple!(A 0, B 1, C 2, D 3, E 4);
tuple!(A 0, B 1, C 2, D 3, E 4, F 5);

/// A keyed section the list of its fields, a verbatim one its bytes.
impl Rec for osis_commit::SectionSeal {
    fn to(&self) -> Value {
        match self {
            osis_commit::SectionSeal::Keyed { ais, under, nonce, key } => Value::List(vec![ais.to(), under.to(), nonce.to(), key.to()]),
            osis_commit::SectionSeal::Verbatim(s) => Value::Bytes(s.to_bytes()),
        }
    }
    fn from(v: &Value) -> Option<Self> {
        if let Value::Bytes(b) = v {
            return Some(osis_commit::SectionSeal::Verbatim(osis_commit::Section::from_bytes(b).ok()?));
        }
        let (ais, under, nonce, key) = Rec::from(v)?;
        Some(osis_commit::SectionSeal::Keyed { ais, under, nonce, key })
    }
}
use crate::sync::BlobSeal;
rec!(BlobSeal { len, key, sections });

impl Rec for osis_base::ActorKeys {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        osis_base::ActorKeys::from_value(v)
    }
}
impl Rec for bool {
    fn to(&self) -> Value {
        Value::Bool(*self)
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }
}
impl<T: Rec> Rec for Arc<T> {
    fn to(&self) -> Value {
        (**self).to()
    }
    fn from(v: &Value) -> Option<Self> {
        T::from(v).map(Arc::new)
    }
}
impl Rec for osis_schema::core_types::RetentionSetting {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        Codec::from_value(v).ok()
    }
}
impl Rec for osis_base::PurgeBy {
    fn to(&self) -> Value {
        Value::uint(*self as u64)
    }
    fn from(v: &Value) -> Option<Self> {
        osis_base::PurgeBy::from_id(<u32 as Rec>::from(v)?.into())
    }
}
impl Rec for Time {
    fn to(&self) -> Value {
        self.0.to()
    }
    fn from(v: &Value) -> Option<Self> {
        Rec::from(v).map(Time)
    }
}
use osis_crdt::Fact;
rec!(Fact { by, on_replace, purge_author });
use osis_perm::{Grant, Point};
rec!(Point { ts, node, commit });
rec!(Grant { role, until, may_grant, retain, floor });

/// A thing by its 15 tid bytes, a key by its 32.
impl Rec for osis_base::Actor {
    fn to(&self) -> Value {
        match self {
            osis_base::Actor::Thing(t) => t.to(),
            osis_base::Actor::Key(k) => Value::Bytes(k.0.to_vec()),
        }
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Bytes(b) if b.len() == 32 => Some(osis_base::Actor::Key(osis_base::KeyActorId(b.as_slice().try_into().ok()?))),
            v => Some(osis_base::Actor::Thing(Rec::from(v)?)),
        }
    }
}
impl Rec for Ts {
    fn to(&self) -> Value {
        Value::uint(self.to_u64())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Int(i) => Ts::from_u64(u64::try_from(*i).ok()?),
            _ => None,
        }
    }
}
impl Rec for Role {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        Role::from_value(v).ok()
    }
}
impl Rec for osis_schema::core_types::BoxKey {
    fn to(&self) -> Value {
        self.to_value()
    }
    fn from(v: &Value) -> Option<Self> {
        Codec::from_value(v).ok()
    }
}
impl Rec for Value {
    fn to(&self) -> Value {
        self.clone()
    }
    fn from(v: &Value) -> Option<Self> {
        Some(v.clone())
    }
}
impl Rec for osis_base::Link {
    fn to(&self) -> Value {
        Value::Link(Box::new(*self))
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Link(l) => Some(**l),
            _ => None,
        }
    }
}
impl Rec for Dot {
    fn to(&self) -> Value {
        records::dot_value(self)
    }
    fn from(v: &Value) -> Option<Self> {
        records::dot_of(v).ok()
    }
}
impl Rec for osis_base::Ak {
    fn to(&self) -> Value {
        Value::Str(self.as_str().to_string())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::Str(s) => osis_base::Ak::new(s).ok(),
            _ => None,
        }
    }
}
impl Rec for osis_crdt::Frontiers {
    fn to(&self) -> Value {
        Value::List(self.sources().map(|(s, c)| Value::List(vec![s.to(), Value::uint(c)])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let mut out = osis_crdt::Frontiers::default();
        for e in x {
            let (s, c) = <(osis_crdt::Source, usize) as Rec>::from(e)?;
            out.insert(&s, c as u64).then_some(())?;
        }
        Some(out)
    }
}
impl Rec for crate::retention::snapshot::Spans {
    fn to(&self) -> Value {
        Value::List(self.entries().map(|(s, lo, hi)| Value::List(vec![s.to(), Value::uint(lo), Value::uint(hi)])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let e = x.iter().map(<(osis_crdt::Source, usize, usize) as Rec>::from).collect::<Option<Vec<_>>>()?;
        Some(crate::retention::snapshot::Spans::of(e.into_iter().map(|(s, lo, hi)| (s, lo as u64, hi as u64))))
    }
}
impl Rec for crate::retention::snapshot::Carried {
    fn to(&self) -> Value {
        self.spans().to()
    }
    fn from(v: &Value) -> Option<Self> {
        Some(crate::retention::snapshot::Carried::of(Rec::from(v)?))
    }
}
impl<T: Rec + Ord> Rec for BTreeSet<T> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(Rec::to).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        x.iter().map(T::from).collect()
    }
}
impl<T: Rec> Rec for Vec<T> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(Rec::to).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        x.iter().map(T::from).collect()
    }
}
/// Its entries as pairs, in key order.
impl<K: Rec + Ord, V: Rec> Rec for BTreeMap<K, V> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(|(k, v)| Value::List(vec![k.to(), v.to()])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        x.iter().map(<(K, V) as Rec>::from).collect()
    }
}
impl Rec for osis_crdt::Source {
    fn to(&self) -> Value {
        Value::Bytes(match self.kind() {
            osis_crdt::SourceKind::Session(s) => s.to_bytes().to_vec(),
            osis_crdt::SourceKind::Commit(c) => c.0.to_vec(),
            osis_crdt::SourceKind::Derived(_) => Vec::new(),
        })
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::Bytes(b) = v else { return None };
        if let Ok(s) = <[u8; 31]>::try_from(b.as_slice()) {
            return Some(osis_crdt::Source::session(osis_crdt::Session::from_bytes(&s)));
        }
        Some(osis_crdt::Source::commit(CommitId(b.as_slice().try_into().ok()?)))
    }
}
/// A range `[source, lo, hi]`, a commit its ID, dots `[source, counters]`.
impl Rec for super::Owned {
    fn to(&self) -> Value {
        match self {
            super::Owned::Range { src, lo, hi } => Value::List(vec![src.to(), lo.to(), hi.to()]),
            super::Owned::Commit(c) => c.to(),
            super::Owned::Dots { src, ctrs } => Value::List(vec![src.to(), ctrs.to()]),
        }
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return Rec::from(v).map(super::Owned::Commit) };
        match x.as_slice() {
            [src, lo, hi] => Some(super::Owned::Range { src: Rec::from(src)?, lo: Rec::from(lo)?, hi: Rec::from(hi)? }),
            [src, ctrs] => Some(super::Owned::Dots { src: Rec::from(src)?, ctrs: Rec::from(ctrs)? }),
            _ => None,
        }
    }
}
impl Rec for () {
    fn to(&self) -> Value {
        Value::List(Vec::new())
    }
    fn from(_: &Value) -> Option<Self> {
        Some(())
    }
}
impl<T: Rec> Rec for Option<T> {
    fn to(&self) -> Value {
        Value::List(self.iter().map(Rec::to).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        match v {
            Value::List(l) if l.is_empty() => Some(None),
            Value::List(l) if l.len() == 1 => Some(Some(T::from(l.first()?)?)),
            _ => None,
        }
    }
}
impl Rec for crate::apply::validity::AddendaParts {
    fn to(&self) -> Value {
        Value::List(self.0.iter().map(|(t, es)| Value::List(vec![t.to(), Value::List(es.iter().map(|(r, l)| Value::List(vec![r.to(), Value::List(l.iter().map(Rec::to).collect())])).collect())])).collect())
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(x) = v else { return None };
        let mut out = Vec::with_capacity(x.len());
        for p in x {
            let Value::List(p) = p else { return None };
            let [t, Value::List(items)] = p.as_slice() else { return None };
            let es = items
                .iter()
                .map(|e| {
                    let Value::List(e) = e else { return None };
                    let [r, Value::List(l)] = e.as_slice() else { return None };
                    Some((Rec::from(r)?, Arc::new(l.iter().map(Rec::from).collect::<Option<_>>()?)))
                })
                .collect::<Option<Vec<_>>>()?;
            out.push((Rec::from(t)?, es));
        }
        Some(crate::apply::validity::AddendaParts(out))
    }
}

impl Rec for crate::apply::validity::PermParts {
    fn to(&self) -> Value {
        let grants = self
            .grants
            .iter()
            .map(|(ai, es)| {
                let es = es
                    .iter()
                    .map(|(d, k, v)| {
                        let v = match v {
                            None => Value::Int(0),
                            Some(v) => v.to(),
                        };
                        Value::List(vec![records::dot_value(d), k.to(), v])
                    })
                    .collect();
                Value::List(vec![Value::uint(*ai as u64), Value::List(es)])
            })
            .collect();
        Value::List(vec![Value::List(grants), Value::List(self.keys.values().map(osis_base::ActorKeys::to_value).collect()), Value::List(self.secrets.iter().map(|(a, s)| Value::List(vec![a.to(), Value::Bytes(s.to_vec())])).collect())])
    }
    fn from(v: &Value) -> Option<Self> {
        let Value::List(v) = v else { return None };
        let [Value::List(grants), Value::List(keys), Value::List(secrets)] = v.as_slice() else { return None };
        let mut out = crate::apply::validity::PermParts::default();
        for k in keys {
            let k = osis_base::ActorKeys::from_value(k)?;
            out.keys.insert(k.id(), k);
        }
        for s in secrets {
            let Value::List(s) = s else { return None };
            let [a, Value::Bytes(b)] = s.as_slice() else { return None };
            out.secrets.insert(Rec::from(a)?, b.as_slice().try_into().ok()?);
        }
        for p in grants {
            let Value::List(p) = p else { return None };
            let [ai, Value::List(items)] = p.as_slice() else { return None };
            let es = items
                .iter()
                .map(|e| {
                    let Value::List(e) = e else { return None };
                    let [d, k, v] = e.as_slice() else { return None };
                    let v = match v {
                        Value::Int(0) => None,
                        v => Some(Rec::from(v)?),
                    };
                    Some((records::dot_of(d).ok()?, Rec::from(k)?, v))
                })
                .collect::<Option<Vec<_>>>()?;
            out.grants.push((<usize as Rec>::from(ai)?, es));
        }
        Some(out)
    }
}

/// `x`'s canonical bytes.
pub(crate) fn enc<T: Rec>(x: &T) -> Vec<u8> {
    osis_base::encode(&x.to())
}

/// What `enc` gave `b` for.
pub(crate) fn dec<T: Rec>(b: &[u8]) -> Result<T> {
    let lim = osis_base::Limits::new(2 * osis_base::format::MAX_OBJECT_DEPTH, b.len());
    let v = osis_base::decode(b, &lim).map_err(|_| Error::Corrupt("stored row"))?;
    T::from(&v).ok_or(Error::Corrupt("stored row"))
}
