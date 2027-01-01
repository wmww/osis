//! Typed aspect keys (notes/api.md). `Aspect<T>` (a value aspect) and `Signal<T>` (a `~`
//! key) are constants (generated per declared AK, or the core ones in `core_types`), or made of a schema read at run
//! time, their values then `Value`s. `Ak` is the untyped key, for the engine: an app's key is a `Key`, a `RawKey` too.

use crate::codec::Codec;
use crate::path::{Path, PathError, PathErrorKind};
use crate::schema::{AspectDefaults, Schema};
use crate::statics::StaticSchema;
use crate::typed::{typed_read, validate_write};
use crate::types::Type;
use osis_base::{Ak, Value};
use std::marker::PhantomData;
use std::sync::Arc;

/// A schema as keys hold it.
#[derive(Clone)]
pub enum SchemaRef {
    /// Compiled in.
    Static(&'static StaticSchema),
    /// Read at run time.
    Shared(Arc<Schema>),
}

impl std::ops::Deref for SchemaRef {
    type Target = Schema;
    fn deref(&self) -> &Schema {
        match self {
            SchemaRef::Static(s) => s.get(),
            SchemaRef::Shared(s) => s,
        }
    }
}

impl std::fmt::Debug for SchemaRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Schema(revision {})", self.revision)
    }
}

#[doc(hidden)]
pub trait RawKey {
    /// The Rust type its values read as.
    type T: Codec;
    #[doc(hidden)]
    fn ak(&self) -> &str;
    #[doc(hidden)]
    /// The writer's schema; `None` for an untyped write (untyped defaults).
    fn schema(&self) -> Option<&Schema>;
    #[doc(hidden)]
    /// `schema`, to keep: a pointer's copy.
    fn shared_schema(&self) -> Option<SchemaRef>;
    #[doc(hidden)]
    /// Typed read (reader defaults, open structs), then into `T`.
    fn decode(&self, v: &Value) -> Result<Self::T, PathError>;
    #[doc(hidden)]
    fn encode(&self, t: &Self::T) -> Value;

    #[doc(hidden)]
    /// The aspect's type in its schema.
    fn ty(&self) -> Option<&Type> {
        self.schema()?.aspects.get(self.ak()).map(|a| &a.ty)
    }
    #[doc(hidden)]
    /// Purge-by and expiry a write puts into its delta (untyped: purgeable by admins, no expiry).
    fn defaults(&self) -> AspectDefaults {
        self.schema().and_then(|s| s.defaults(self.ak())).unwrap_or_default()
    }
    #[doc(hidden)]
    /// The `+` marker (spec/data-model.md §2), typed or not: its writes are held in memory,
    /// never in durable commits.
    fn ephemeral(&self) -> bool {
        Ak::markers_of(self.ak()).ephemeral
    }
    #[doc(hidden)]
    /// The `^` marker: writing it needs admin.
    fn admin_only(&self) -> bool {
        Ak::markers_of(self.ak()).admin_only
    }
    #[doc(hidden)]
    /// The `~` marker: it has no current value; it is only fired.
    fn signal(&self) -> bool {
        Ak::markers_of(self.ak()).signal
    }
    #[doc(hidden)]
    /// Validates a write against the writer's schema (spec/versioning.md §5); untyped writes
    /// always pass.
    fn validate(&self, v: &Value) -> Result<(), PathError> {
        match self.schema() {
            None => Ok(()),
            Some(s) => validate_write(s, v, self.ty().ok_or_else(|| undeclared(self.ak()))?),
        }
    }
}

/// What a call of the `osis` API takes as an aspect's key: an `Aspect` or a `Signal`, never a bare name.
pub trait Key: RawKey {}

impl<T: Codec> Key for Aspect<T> {}
impl<T: Codec> Key for Signal<T> {}

fn undeclared(ak: &str) -> PathError {
    PathError::new(Path::root(), PathErrorKind::Schema(format!("{ak} is not declared by its schema")))
}

impl RawKey for Ak {
    type T = Value;
    fn ak(&self) -> &str {
        self.as_str()
    }
    fn schema(&self) -> Option<&Schema> {
        None
    }
    fn shared_schema(&self) -> Option<SchemaRef> {
        None
    }
    fn decode(&self, v: &Value) -> Result<Value, PathError> {
        Ok(v.clone())
    }
    fn encode(&self, t: &Value) -> Value {
        t.clone()
    }
}

/// An aspect's name, as a key holds it.
#[derive(Clone)]
enum Name {
    /// A generated constant's, checked as it was built.
    Static(&'static str),
    Read(Ak),
}

/// The key of a value aspect: its name, and as what type its values read. Constants of it are generated from a schema; one
/// read at run time gives it over `Value`s.
pub struct Aspect<T> {
    ak: Name,
    /// None: whatever is there, as it is stored.
    schema: Option<SchemaRef>,
    _t: PhantomData<fn() -> T>,
}

impl<T> Aspect<T> {
    /// Fails the build, in a `const` item, unless `ak` parses as an AK of a value aspect (no
    /// `~`): every generated key constant is checked so (`Ak::check`).
    #[doc(hidden)]
    pub const fn new(ak: &'static str, schema: &'static StaticSchema) -> Aspect<T> {
        Aspect { ak: Name::Static(Ak::check(ak, false)), schema: Some(SchemaRef::Static(schema)), _t: PhantomData }
    }

    /// The key of `ak`, whose values `schema` types as `T`.
    #[doc(hidden)]
    pub fn read(ak: Ak, schema: Option<SchemaRef>) -> Aspect<T> {
        Aspect { ak: Name::Read(ak), schema, _t: PhantomData }
    }

    /// Its name.
    pub fn name(&self) -> Ak {
        match &self.ak {
            // checked when built (`new`)
            Name::Static(s) => Ak::new(*s).unwrap_or(Ak::MIN),
            Name::Read(ak) => ak.clone(),
        }
    }

    #[doc(hidden)]
    pub fn as_str(&self) -> &str {
        match &self.ak {
            Name::Static(s) => s,
            Name::Read(ak) => ak.as_str(),
        }
    }
}

impl<T> Clone for Aspect<T> {
    fn clone(&self) -> Self {
        Aspect { ak: self.ak.clone(), schema: self.schema.clone(), _t: PhantomData }
    }
}
impl<T> std::fmt::Debug for Aspect<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Aspect({})", self.as_str())
    }
}

impl<T: Codec> RawKey for Aspect<T> {
    type T = T;
    fn ak(&self) -> &str {
        self.as_str()
    }
    fn schema(&self) -> Option<&Schema> {
        self.schema.as_deref()
    }
    fn shared_schema(&self) -> Option<SchemaRef> {
        self.schema.clone()
    }
    fn decode(&self, v: &Value) -> Result<T, PathError> {
        let Some(s) = self.schema().filter(|_| !T::CHECKS_ITSELF) else { return T::from_value(v) };
        // `created.0` is typed by its exclusivity rule, not the missing-field rule (spec/data-model.md §9)
        if self.as_str() == crate::core_types::names::CREATED {
            <osis_base::CreationRecord as Codec>::from_value(v)?;
            return T::from_value(v);
        }
        let ty = self.ty().ok_or_else(|| undeclared(self.as_str()))?;
        T::from_value(&typed_read(s, v, ty)?)
    }
    fn encode(&self, t: &T) -> Value {
        t.to_value()
    }
    fn validate(&self, v: &Value) -> Result<(), PathError> {
        let Some(s) = self.schema() else { return Ok(()) };
        if T::CHECKS_ITSELF {
            return T::from_value(v).map(|_| ());
        }
        validate_write(s, v, self.ty().ok_or_else(|| undeclared(self.as_str()))?)
    }
}

/// The key of a signal (`~`): its name, and as what type what it is fired with reads, as `Aspect`'s.
pub struct Signal<T>(Aspect<T>);

impl<T> Signal<T> {
    /// Fails the build, in a `const` item, unless `ak` parses as an AK of a signal (`Ak::check`).
    #[doc(hidden)]
    pub const fn new(ak: &'static str, schema: &'static StaticSchema) -> Signal<T> {
        Signal(Aspect { ak: Name::Static(Ak::check(ak, true)), schema: Some(SchemaRef::Static(schema)), _t: PhantomData })
    }

    #[doc(hidden)]
    pub fn read(ak: Ak, schema: Option<SchemaRef>) -> Signal<T> {
        Signal(Aspect::read(ak, schema))
    }

    /// Its name.
    pub fn name(&self) -> Ak {
        self.0.name()
    }
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Signal(self.0.clone())
    }
}
impl<T> std::fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Signal({})", self.0.as_str())
    }
}

impl<T: Codec> RawKey for Signal<T> {
    type T = T;
    fn ak(&self) -> &str {
        self.0.ak()
    }
    fn schema(&self) -> Option<&Schema> {
        self.0.schema()
    }
    fn shared_schema(&self) -> Option<SchemaRef> {
        self.0.shared_schema()
    }
    fn decode(&self, v: &Value) -> Result<T, PathError> {
        self.0.decode(v)
    }
    fn encode(&self, t: &T) -> Value {
        self.0.encode(t)
    }
    fn validate(&self, v: &Value) -> Result<(), PathError> {
        self.0.validate(v)
    }
}
