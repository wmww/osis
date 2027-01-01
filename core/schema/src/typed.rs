//! Typed reads and write validation (spec/versioning.md §5): a read projects a value onto a type
//! (known fields only, reader defaults filled), failing with the path on an unknown enum case, a
//! type mismatch or a missing field without default. A write must carry every declared field and
//! no undeclared one.

use crate::path::{Path, PathError, PathErrorKind as K, Step};
use crate::schema::{MAX_WORK, Schema};
use crate::types::Type;
use osis_base::Value;
use osis_base::format::MAX_VALUE_DEPTH;
use osis_base::{ValueMap, ValueSet};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Read,
    Write,
}

/// Typed read of `v` as `ty`: the projection (unknown field IDs dropped, absent defaulted fields
/// filled). Large values may be links (spec/data-model.md §6) and pass as they are, where the type
/// takes one (`takes_link`).
pub fn typed_read(schema: &Schema, v: &Value, ty: &Type) -> Result<Value, PathError> {
    typed_read_at(schema, v, ty, false)
}

/// `typed_read` at a position that is atomic (inside a set element or map key) or not.
pub(crate) fn typed_read_at(schema: &Schema, v: &Value, ty: &Type, atomic: bool) -> Result<Value, PathError> {
    Walk { schema, mode: Mode::Read, path: Vec::new(), built: &mut 0, most: usize::MAX }.walk(v, ty, atomic)
}

/// `typed_read` of a default, its work counted in `built` (`MAX_WORK`).
pub(crate) fn read_default(schema: &Schema, v: &Value, ty: &Type, built: &mut usize) -> Result<Value, PathError> {
    Walk { schema, mode: Mode::Read, path: Vec::new(), built, most: MAX_WORK }.walk(v, ty, false)
}

/// Validates a write of `v` as `ty` against the writer's schema.
pub fn validate_write(schema: &Schema, v: &Value, ty: &Type) -> Result<(), PathError> {
    write_within(schema, v, ty, &mut 0, usize::MAX)
}

/// `validate_write` of a default, its work counted in `built` (`MAX_WORK`).
pub(crate) fn validate_default(schema: &Schema, v: &Value, ty: &Type, built: &mut usize) -> Result<(), PathError> {
    write_within(schema, v, ty, built, MAX_WORK)
}

fn write_within(schema: &Schema, v: &Value, ty: &Type, built: &mut usize, most: usize) -> Result<(), PathError> {
    if v.depth() > MAX_VALUE_DEPTH {
        return Err(PathError::new(Path::root(), K::TooDeep));
    }
    Walk { schema, mode: Mode::Write, path: Vec::new(), built, most }.walk(v, ty, false).map(|_| ())
}

/// The type at `path` under `ty`, with whether that position is atomic (inside a set element or
/// map key). Index and key steps need no value: they name the element type.
pub fn type_at(schema: &Schema, ty: &Type, path: &Path) -> Result<(Type, bool), PathError> {
    let mut cur = ty.clone();
    let mut atomic = false;
    for (i, s) in path.0.iter().enumerate() {
        let err = |k| PathError::new(Path(path.0.get(..=i).map(<[Step]>::to_vec).unwrap_or_default()), k);
        let t = schema.expand(&cur).map_err(|e| err(K::Schema(e)))?.into_owned();
        cur = match (s, t) {
            (Step::Field(id), Type::Struct(st)) => st.fields.get(id).map(|f| f.ty.clone()).ok_or_else(|| err(K::NotFound))?,
            (Step::Case(id), Type::Enum(en)) => {
                en.cases.get(id).and_then(|c| c.payload.clone()).ok_or_else(|| err(K::NotFound))?
            }
            (Step::Index(_), Type::List(e)) => *e,
            (Step::Elem(_), Type::Set(e)) => {
                atomic = true;
                *e
            }
            (Step::Key(_), Type::Map(_, v)) => *v,
            (_, Type::Any) => Type::Any,
            _ => return Err(err(K::NotFound)),
        };
    }
    Ok((cur, atomic))
}

/// The sub-value of `v` at `path` (untyped; always works on any data).
pub fn value_at<'a>(v: &'a Value, path: &Path) -> Option<&'a Value> {
    let mut cur = v;
    for s in &path.0 {
        cur = match (s, cur) {
            (Step::Field(id), Value::Map(m)) => m.get(&Value::Int(i64::try_from(*id).ok()?))?,
            (Step::Case(id), Value::Enum(c, Some(p))) if c == id => p,
            (Step::Key(k), Value::Map(m)) => m.get(k)?,
            (Step::Index(i), Value::List(l)) => l.get(*i)?,
            (Step::Elem(e), Value::Set(s)) => s.get(e)?,
            _ => return None,
        };
    }
    Some(cur)
}

/// Whether a position of (expanded) type `t` may hold a link (spec/data-model.md §6): a blob,
/// string or `any`, or (`atomic`: inside a set element or map key) any type but a small one, whose values
/// can never exceed `CHUNK_THRESHOLD`.
fn takes_link(t: &Type, atomic: bool) -> bool {
    let small = match t {
        Type::Bool | Type::Int | Type::Float | Type::Strong | Type::Weak | Type::Ref | Type::Counter(_) | Type::Max(_) | Type::Min(_) => true,
        Type::Enum(en) => en.cases.values().all(|c| c.payload.is_none()),
        _ => false,
    };
    matches!(t, Type::Any | Type::String | Type::Blob) || (atomic && !small)
}

/// Whether `v`, at a position of type `ty` (`atomic`: inside a set element or map key), holds a
/// link where the type takes none (spec/data-model.md §6). Only links count: positions the type
/// does not declare, and values of another kind, are not looked into.
pub fn misplaced_link(schema: &Schema, v: &Value, ty: &Type, atomic: bool) -> bool {
    let Ok(t) = schema.expand(ty) else { return false };
    let t = t.as_ref();
    let at = |x: &Value, ty: &Type, atomic: bool| misplaced_link(schema, x, ty, atomic);
    match (t, v) {
        (_, Value::Link(_)) => !takes_link(t, atomic),
        (Type::Counter(i) | Type::Max(i) | Type::Min(i), _) => at(v, i, atomic),
        (Type::List(e), Value::List(xs)) => xs.iter().any(|x| at(x, e, atomic)),
        (Type::Set(e), Value::Set(xs)) => xs.iter().any(|x| at(x, e, true)),
        (Type::Map(kt, vt), Value::Map(m)) => m.iter().any(|(k, x)| at(k, kt, true) || at(x, vt, atomic)),
        (Type::Struct(st), Value::Map(m)) => m.iter().any(|(k, x)| match k {
            Value::Int(id) => u64::try_from(*id).ok().and_then(|id| st.fields.get(&id)).is_some_and(|f| at(x, &f.ty, atomic)),
            _ => false,
        }),
        (Type::Enum(en), Value::Enum(c, Some(p))) => en.cases.get(c).and_then(|c| c.payload.as_ref()).is_some_and(|pt| at(p, pt, atomic)),
        _ => false,
    }
}

struct Walk<'s, 'v, 'b> {
    schema: &'s Schema,
    mode: Mode,
    /// Where the walk is, borrowing the keys and elements stepped through: a `Path` is made only
    /// for an error.
    path: Vec<At<'v>>,
    /// Type nodes its expansions built, and the most they may.
    built: &'b mut usize,
    most: usize,
}

/// A `Step` borrowing its value.
#[derive(Clone, Copy)]
enum At<'v> {
    Field(u64),
    Case(u64),
    Key(&'v Value),
    Index(usize),
    Elem(&'v Value),
}

impl At<'_> {
    fn step(self) -> Step {
        match self {
            At::Field(id) => Step::Field(id),
            At::Case(id) => Step::Case(id),
            At::Key(k) => Step::Key(k.clone()),
            At::Index(i) => Step::Index(i),
            At::Elem(e) => Step::Elem(e.clone()),
        }
    }
}

fn kind_name(t: &Type) -> &'static str {
    match t {
        Type::String | Type::Text => "string",
        Type::Blob => "blob",
        Type::Bool => "bool",
        Type::Int => "int",
        Type::Float => "float",
        Type::Strong => "strong",
        Type::Weak => "weak",
        Type::Ref => "ref",
        Type::List(_) => "list",
        Type::Set(_) => "set",
        Type::Map(..) => "map",
        Type::Struct(_) => "struct",
        Type::Enum(_) => "enum",
        _ => "value",
    }
}

impl<'v> Walk<'_, 'v, '_> {
    fn err(&self, k: K) -> PathError {
        PathError::new(Path(self.path.iter().map(|a| a.step()).collect()), k)
    }

    fn nested(&mut self, s: At<'v>, v: &'v Value, ty: &Type, atomic: bool) -> Result<Value, PathError> {
        self.path.push(s);
        let r = self.walk(v, ty, atomic);
        self.path.pop();
        r
    }

    fn walk(&mut self, v: &'v Value, ty: &Type, atomic: bool) -> Result<Value, PathError> {
        let t = self.schema.expand_counting(ty, self.built).map_err(|e| self.err(K::Schema(e)))?;
        if *self.built > self.most {
            return Err(self.err(K::Schema("its types expand too far".into())));
        }
        let t = t.as_ref();
        match (t, v) {
            (Type::Any, _) => return Ok(v.clone()),
            (Type::Counter(i) | Type::Max(i) | Type::Min(i), _) => {
                // Only int or float inside, so this never re-enters a wrapper.
                return match self.schema.expand(i).map_err(|e| self.err(K::Schema(e)))?.as_ref() {
                    n @ (Type::Int | Type::Float) => self.walk(v, n, atomic),
                    _ => Err(self.err(K::Schema("counter, max and min take int or float".into()))),
                };
            }
            (_, Value::Unknown(u)) => return Err(self.err(K::UnknownTag(u.tag()))),
            (_, Value::Link(_)) if takes_link(t, atomic) => return Ok(v.clone()),
            _ => {}
        }
        match (t, v) {
            (Type::String | Type::Text, Value::Str(_))
            | (Type::Blob, Value::Bytes(_))
            | (Type::Bool, Value::Bool(_))
            | (Type::Int, Value::Int(_))
            | (Type::Float, Value::Float(_))
            | (Type::Strong | Type::Ref, Value::Strong(_))
            | (Type::Weak | Type::Ref, Value::Weak(_)) => Ok(v.clone()),
            (Type::List(e), Value::List(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for (i, x) in items.iter().enumerate() {
                    out.push(self.nested(At::Index(i), x, e, atomic)?);
                }
                Ok(Value::List(out))
            }
            (Type::Set(e), Value::Set(items)) => {
                let mut out = Vec::with_capacity(items.len());
                for x in items {
                    out.push(self.nested(At::Elem(x), x, e, true)?);
                }
                // Distinct elements may project to one value (unknown fields dropped): the
                // projection holds the first once, as the set read would. Dropped fields can reorder
                // peer data, so `collect`, not an insert per element (`collect` keeps the last).
                Ok(Value::Set(out.into_iter().rev().collect::<ValueSet>()))
            }
            (Type::Map(kt, vt), Value::Map(m)) => {
                let mut out = Vec::with_capacity(m.len());
                for (k, x) in m {
                    let k2 = self.nested(At::Key(k), k, kt, true)?;
                    let x2 = self.nested(At::Key(k), x, vt, atomic)?;
                    out.push((k2, x2));
                }
                // Keys projecting to one value: the later entry wins in the projection. Only for
                // keys the writer sees as equal (unknown struct fields in a key).
                Ok(Value::Map(out.into_iter().collect::<ValueMap>()))
            }
            (Type::Struct(st), Value::Map(m)) => {
                let mut out = ValueMap::new();
                for k in m.keys() {
                    match k {
                        Value::Int(id) if *id >= 0 => {
                            if self.mode == Mode::Write && !st.fields.contains_key(&id.unsigned_abs()) {
                                return Err(self.err(K::UndeclaredField(id.unsigned_abs())));
                            }
                        }
                        _ => return Err(self.err(K::Mismatch { expected: "struct (int keys)" })),
                    }
                }
                for (id, f) in &st.fields {
                    let key = Value::Int(i64::try_from(*id).map_err(|_| self.err(K::Schema("field ID out of range".into())))?);
                    let x = match m.get(&key) {
                        Some(x) => self.nested(At::Field(*id), x, &f.ty, atomic)?,
                        None if self.mode == Mode::Read => match self.schema.default_of(f) {
                            Some(d) => d,
                            None => return Err(self.err(K::MissingField(*id))),
                        },
                        None => return Err(self.err(K::MissingField(*id))),
                    };
                    out.insert(key, x);
                }
                Ok(Value::Map(out))
            }
            (Type::Enum(en), Value::Enum(c, p)) => {
                let case = en.cases.get(c).ok_or_else(|| self.err(K::UnknownCase(*c)))?;
                match (&case.payload, p) {
                    (None, None) => Ok(v.clone()),
                    (Some(pt), Some(x)) => Ok(Value::Enum(*c, Some(Box::new(self.nested(At::Case(*c), x, pt, atomic)?)))),
                    (Some(_), None) => Err(self.err(K::MissingPayload(*c))),
                    (None, Some(_)) => Err(self.err(K::UnexpectedPayload(*c))),
                }
            }
            _ => Err(self.err(K::Mismatch { expected: kind_name(t) })),
        }
    }
}
