//! A module's own state, declared as one struct with private fields by the module that owns it and
//! held as one field of `Indexes`, `State` or `Core`: others go through the module's functions.

/// Declares a set of indexes (`maps`, `facts::Facts`) and its `Indexed` impl, so none is left
/// out of a commit, the write count or the index check. An index marked `= apart` differs from
/// one loaded afresh by design (an event, a work list, a table's output judged again at an
/// open), or is compared on its own: the check does not compare it entry by entry, and a node opened again is
/// held to it (`Engine::standing`). One marked `= session` is this run's alone, as its doc says why: no open gives
/// it. `=> value` is an index's first value where not its default.
macro_rules! indexes {
    ($(#[$o:meta])* $v:vis struct $name:ident { $($(#[$a:meta])* $fv:vis $f:ident: $t:ty $(= $apart:ident)? $(=> $init:expr)?,)* }) => {
        $(#[$o])*
        #[derive(Clone, Debug)]
        $v struct $name {
            $($(#[$a])* $fv $f: $t,)*
        }

        impl Default for $name {
            fn default() -> Self {
                let mut g = $name { $($f: $crate::engine::declare::or_default!($($init)?),)* };
                $crate::engine::maps::Indexed::name(&mut g, "");
                g
            }
        }

        impl $crate::engine::maps::Indexed for $name {
            fn commit(&mut self) {
                $(self.$f.commit();)*
            }
            /// Each index's stamps named by its field.
            fn name(&mut self, _: &'static str) {
                $(self.$f.name(concat!("index: ", stringify!($f)));)*
            }
            fn writes(&self) -> u64 {
                0 $(+ self.$f.writes())*
            }
            fn store(&self, ix: &$crate::engine::Indexes, txn: &mut osis_store::Transaction<'_>, all: bool) -> $crate::error::Result<()> {
                $(self.$f.store(ix, txn, all)?;)*
                Ok(())
            }
            fn unstored(&self) -> bool {
                false $(|| self.$f.unstored())*
            }
            fn load(&mut self, txn: &mut osis_store::Transaction<'_>) -> $crate::error::Result<()> {
                $(self.$f.load(txn)?;)*
                Ok(())
            }
            fn checked(&self, ix: &$crate::engine::Indexes, txn: &mut osis_store::Transaction<'_>) -> $crate::error::Result<()> {
                $(self.$f.checked(ix, txn)?;)*
                Ok(())
            }
            fn tables<'a>(&'a self, _: &'static str, out: &mut Vec<(&'static str, &'a dyn $crate::engine::maps::Table)>) {
                $($crate::engine::declare::compared!(self, $f, out $(, $apart)?);)*
            }
            fn apart<'a>(&'a self, out: &mut Vec<(&'static str, &'a dyn $crate::engine::maps::Table)>) {
                $($crate::engine::declare::reopened!(self, $f, out $(, $apart)?);)*
            }
        }
    };
}
pub(crate) use indexes;

/// An index's first value (`indexes`).
macro_rules! or_default {
    () => {
        Default::default()
    };
    ($init:expr) => {
        $init
    };
}
pub(crate) use or_default;

/// One index of a set as the index check compares it (`indexes`).
macro_rules! compared {
    ($s:ident, $f:ident, $out:ident) => {
        $s.$f.tables(stringify!($f), $out)
    };
    ($s:ident, $f:ident, $out:ident, $how:ident) => {
        let _ = (&$s.$f, &$out);
    };
}
pub(crate) use compared;

/// One index of a set as a node opened again is held to it (`indexes`).
macro_rules! reopened {
    ($s:ident, $f:ident, $out:ident) => {
        $s.$f.apart($out)
    };
    ($s:ident, $f:ident, $out:ident, apart) => {
        $s.$f.tables(stringify!($f), $out);
        $s.$f.apart($out)
    };
    ($s:ident, $f:ident, $out:ident, session) => {
        let _ = (&$s.$f, &$out);
    };
}
pub(crate) use reopened;

/// Declares a set of memos and cutoffs (`osis_base::memo`), each with the name its costs go by
/// (`= "name"`), and of what is kept in memory beside them.
macro_rules! derived {
    (shared $($rest:tt)*) => {
        $crate::engine::declare::derived! { $($rest)* }
        $crate::engine::declare::shared! { $($rest)* }
    };
    ($(#[$o:meta])* $v:vis struct $name:ident { $($(#[$a:meta])* $fv:vis $f:ident: $t:ty $(= $n:literal)?,)* }) => {
        $(#[$o])*
        #[derive(Clone)]
        $v struct $name {
            $($(#[$a])* $fv $f: $t,)*
        }

        impl Default for $name {
            fn default() -> Self {
                $name { $($f: $crate::engine::declare::named!($t $(, $n)?),)* }
            }
        }
    };
}
pub(crate) use derived;

/// A field's first value (`derived`).
macro_rules! named {
    ($t:ty) => {
        <$t>::default()
    };
    ($t:ty, $n:literal) => {
        <$t>::new($n)
    };
}
pub(crate) use named;

/// A set of `State` (`derived`): its answers are a committed view's too (`State::view_copy`).
macro_rules! shared {
    ($(#[$o:meta])* $v:vis struct $name:ident { $($(#[$a:meta])* $fv:vis $f:ident: $t:ty = $n:literal,)* }) => {
        impl $name {
            pub(crate) fn share(&self) -> $name {
                $name { $($f: self.$f.share(),)* }
            }
        }
    };
}
pub(crate) use shared;
