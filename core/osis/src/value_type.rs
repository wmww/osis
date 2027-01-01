//! `Type`: what a schema says an aspect's values look like, for code that handles
//! aspects it was not generated for (a form, a command line). Types may be recursive, so what is
//! nested in one is expanded when asked for.

use osis_base::Value;
use osis_schema::{SchemaRef, Type as Ty};

/// The shape of a value (`Type::shape`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A string, replaced whole (`Value::Str`).
    String,
    /// Text that merges by character (`Value::Str`).
    Text,
    /// `Value::Bytes`.
    Bytes,
    /// `Value::Bool`.
    Bool,
    /// `Value::Int`.
    Int,
    /// `Value::Float`.
    Float,
    /// A strong reference to a thing (`Value::Strong`).
    Strong,
    /// A weak reference to a thing (`Value::Weak`).
    Weak,
    /// A strong or a weak, the writer's choice (`Value::Strong`, `Value::Weak`).
    Ref,
    /// A moment, in milliseconds (`Value::Int`).
    Time,
    /// A length of time, in milliseconds (`Value::Int`).
    Duration,
    /// A calendar day with no zone: days since 1970-01-01 (`Value::Int`).
    Date,
    /// A wall-clock time with no zone: milliseconds since 1970-01-01T00:00 (`Value::Int`).
    LocalTime,
    /// Anything.
    Any,
    /// A value or nothing: `Value::Enum(0, None)`, or `Value::Enum(1, Some(value))`.
    Optional(Type),
    /// One of several cases, maybe each with a value of its own (`Value::Enum(id, value)`).
    Cases(Vec<Case>),
    /// Named fields (`Value::Map`, by `Value::Int(id)`).
    Record(Vec<Field>),
    /// `Value::List`.
    List(Type),
    /// `Value::Set`.
    Set(Type),
    /// `Value::Map`: keys, values.
    Map(Type, Type),
    /// A number that adds what each writer contributes (`WriteAt::edit`).
    Counter(Type),
    /// The largest value contributed.
    Max(Type),
    /// The smallest value contributed.
    Min(Type),
}

/// A case of `Shape::Cases`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Case {
    /// Its id: `Value::Enum(id, ..)`, `Step::Case(id)`.
    pub id: u64,
    /// Its name.
    pub name: String,
    /// Its payload's type, if it has one.
    pub value: Option<Type>,
}

/// A field of `Shape::Record`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// Its id: `Value::Int(id)`, `Step::Field(id)`.
    pub id: u64,
    /// Its name.
    pub name: String,
    /// Its type.
    pub ty: Type,
    /// What it reads as when absent.
    pub default: Option<Value>,
}

/// A type as a schema declares it: of a key's values (`AnyKey::value_type`), or inside another.
#[derive(Clone)]
pub struct Type {
    schema: SchemaRef,
    ty: Ty,
}

impl std::fmt::Debug for Type {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name())
    }
}

impl PartialEq for Type {
    fn eq(&self, o: &Type) -> bool {
        self.ty == o.ty && *self.schema == *o.schema
    }
}

impl Eq for Type {}

impl Type {
    /// Its shape.
    pub fn shape(&self) -> Shape {
        describe(&self.schema, &self.ty)
    }

    /// The name it was declared by, short (`string`, `date`, `option<string>`).
    pub fn name(&self) -> String {
        type_name(&self.ty)
    }

    /// The type at `path` inside it, as a write there is checked (`Any` within an untyped
    /// position); `None` where it has no such position.
    pub fn at(&self, path: &osis_schema::Path) -> Option<Type> {
        let (ty, _) = osis_schema::type_at(&self.schema, &self.ty, path).ok()?;
        Some(Type { schema: self.schema.clone(), ty })
    }
}

/// `ty` of `schema`.
pub(crate) fn nested(schema: SchemaRef, ty: Ty) -> Type {
    Type { schema, ty }
}

fn type_name(t: &Ty) -> String {
    match t {
        Ty::String => "string".into(),
        Ty::Blob => "blob".into(),
        Ty::Bool => "bool".into(),
        Ty::Int => "int".into(),
        Ty::Float => "float".into(),
        Ty::Strong => "strong".into(),
        Ty::Weak => "weak".into(),
        Ty::Ref => "ref".into(),
        Ty::Any => "any".into(),
        Ty::Text => "text".into(),
        Ty::List(e) => format!("list<{}>", type_name(e)),
        Ty::Set(e) => format!("set<{}>", type_name(e)),
        Ty::Map(k, v) => format!("map<{}, {}>", type_name(k), type_name(v)),
        Ty::Struct(_) => "struct".into(),
        Ty::Enum(_) => "enum".into(),
        Ty::Counter(e) => format!("counter<{}>", type_name(e)),
        Ty::Max(e) => format!("max<{}>", type_name(e)),
        Ty::Min(e) => format!("min<{}>", type_name(e)),
        Ty::Named(n, args) if args.is_empty() => n.clone(),
        Ty::Named(n, args) => format!("{n}<{}>", args.iter().map(type_name).collect::<Vec<_>>().join(", ")),
        Ty::Param(p) => p.clone(),
    }
}

/// Follows names until a shape shows; what cannot be followed (an alias chain past the schema's
/// bound, an unknown name) describes as `Any`, as it would read.
fn describe(s: &SchemaRef, t: &Ty) -> Shape {
    let nested = |ty: &Ty| Type { schema: s.clone(), ty: ty.clone() };
    if let Ty::Named(n, _) = t {
        match n.as_str() {
            "timestamp" => return Shape::Time,
            "duration" => return Shape::Duration,
            "date" => return Shape::Date,
            "localtime" => return Shape::LocalTime,
            _ => {}
        }
    }
    if s.is_option(t) {
        return match s.expand(t).as_deref() {
            Ok(Ty::Enum(e)) => e.cases.get(&1).and_then(|c| c.payload.as_ref()).map_or(Shape::Any, |p| Shape::Optional(nested(p))),
            _ => Shape::Any,
        };
    }
    // one name at a time would see `timestamp` behind an alias; expand first only past those
    if let Ty::Named(n, args) = t
        && let Some(d) = s.types.get(n)
    {
        return describe(s, &d.body.subst(&d.params, args));
    }
    let Ok(ty) = s.expand(t) else { return Shape::Any };
    match ty.as_ref() {
        Ty::String => Shape::String,
        Ty::Text => Shape::Text,
        Ty::Blob => Shape::Bytes,
        Ty::Bool => Shape::Bool,
        Ty::Int => Shape::Int,
        Ty::Float => Shape::Float,
        Ty::Strong => Shape::Strong,
        Ty::Weak => Shape::Weak,
        Ty::Ref => Shape::Ref,
        Ty::Any | Ty::Named(..) | Ty::Param(_) => Shape::Any,
        Ty::List(e) => Shape::List(nested(e)),
        Ty::Set(e) => Shape::Set(nested(e)),
        Ty::Map(k, v) => Shape::Map(nested(k), nested(v)),
        Ty::Counter(e) => Shape::Counter(nested(e)),
        Ty::Max(e) => Shape::Max(nested(e)),
        Ty::Min(e) => Shape::Min(nested(e)),
        Ty::Struct(st) => Shape::Record(st.fields.iter().map(|(id, f)| Field { id: *id, name: f.name.clone(), ty: nested(&f.ty), default: s.default_of(f) }).collect()),
        Ty::Enum(e) => Shape::Cases(e.cases.iter().map(|(id, c)| Case { id: *id, name: c.name.clone(), value: c.payload.as_ref().map(nested) }).collect()),
    }
}
