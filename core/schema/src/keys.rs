//! Typed aspect keys (notes/api.md Keys). `Aspect<T>` (a value aspect) and `Signal<T>` (a `~`
//! key) are constants (generated per declared AK, or the core ones in `core_types`); `Ak` is the
//! untyped key with `T = Value`, for the engine: an app's key is an `AspectKey`, a `RawKey` too.
//! `ValueKey` and `SignalKey` bound what each kind may be asked.

use crate::codec::Codec;
use crate::path::{Path, PathError, PathErrorKind};
use crate::schema::{AspectDefaults, Schema};
use crate::statics::StaticSchema;
use crate::typed::{typed_read, validate_write};
use crate::types::Type;
use osis_base::{Ak, Value};
use std::marker::PhantomData;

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
    /// `schema` as a shared copy (a key holding an `Arc` shares it instead of copying).
    fn shared_schema(&self) -> Option<std::sync::Arc<Schema>> {
        self.schema().map(|s| std::sync::Arc::new(s.clone()))
    }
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

/// What a call of the `osis` API takes as an aspect's key: generated keys and `osis::DynamicAspectKey`, not
/// a bare name.
pub trait AspectKey: RawKey {}

/// A key of a value aspect, which has a current value: read, watched, written. `Aspect`, and
/// `osis::DynamicAspectKey`, whose kind is known only at run time.
pub trait ValueKey: AspectKey {}

/// A key of a signal (`~`), which has no current value: fired, its fires listed and heard.
/// `Signal`, and `osis::DynamicAspectKey`, whose kind is known only at run time.
pub trait SignalKey: AspectKey {}

impl<T: Codec> AspectKey for Aspect<T> {}
impl<T: Codec> ValueKey for Aspect<T> {}
impl<T: Codec> AspectKey for Signal<T> {}
impl<T: Codec> SignalKey for Signal<T> {}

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
    fn decode(&self, v: &Value) -> Result<Value, PathError> {
        Ok(v.clone())
    }
    fn encode(&self, t: &Value) -> Value {
        t.clone()
    }
}

/// A typed key of a value aspect, as generated from a schema: its name and the Rust type its
/// values read as.
pub struct Aspect<T> {
    ak: &'static str,
    schema: &'static StaticSchema,
    _t: PhantomData<fn() -> T>,
}

impl<T> Aspect<T> {
    /// Fails the build, in a `const` item, unless `ak` parses as an AK of a value aspect (no
    /// `~`): every generated key constant is checked so (`Ak::check`).
    #[doc(hidden)]
    pub const fn new(ak: &'static str, schema: &'static StaticSchema) -> Aspect<T> {
        Aspect { ak: Ak::check(ak, false), schema, _t: PhantomData }
    }

    /// Its name.
    pub fn name(&self) -> Ak {
        // checked when built (`new`)
        Ak::new(self.ak).unwrap_or(Ak::MIN)
    }

    /// Its name as text.
    pub const fn as_str(&self) -> &'static str {
        self.ak
    }
}

impl<T> Clone for Aspect<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Aspect<T> {}
impl<T> std::fmt::Debug for Aspect<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Aspect({})", self.ak)
    }
}

impl<T: Codec> RawKey for Aspect<T> {
    type T = T;
    fn ak(&self) -> &str {
        self.ak
    }
    fn schema(&self) -> Option<&Schema> {
        Some(self.schema.get())
    }
    fn decode(&self, v: &Value) -> Result<T, PathError> {
        if T::CHECKS_ITSELF {
            return T::from_value(v);
        }
        let ty = self.ty().ok_or_else(|| undeclared(self.ak))?;
        T::from_value(&typed_read(self.schema.get(), v, ty)?)
    }
    fn encode(&self, t: &T) -> Value {
        t.to_value()
    }
    fn validate(&self, v: &Value) -> Result<(), PathError> {
        if T::CHECKS_ITSELF {
            return T::from_value(v).map(|_| ());
        }
        validate_write(self.schema.get(), v, self.ty().ok_or_else(|| undeclared(self.ak))?)
    }
}

/// A typed key of a signal (`~`), as generated from a schema: its name and the Rust type of
/// what it is fired with.
pub struct Signal<T>(Aspect<T>);

impl<T> Signal<T> {
    /// Fails the build, in a `const` item, unless `ak` parses as an AK of a signal (`Ak::check`).
    #[doc(hidden)]
    pub const fn new(ak: &'static str, schema: &'static StaticSchema) -> Signal<T> {
        Signal(Aspect { ak: Ak::check(ak, true), schema, _t: PhantomData })
    }

    /// Its name.
    pub fn name(&self) -> Ak {
        self.0.name()
    }
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Signal<T> {}
impl<T> std::fmt::Debug for Signal<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Signal({})", self.0.ak)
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
