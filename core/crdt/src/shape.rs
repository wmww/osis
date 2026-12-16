//! Delta shape checks for writers' rules on typed aspects (spec/commits.md §4 Judged alone). A `Slots` is
//! no plain struct: a writer's delta holds none, and a snapshot's has two slots or more, so it
//! writes more than a struct alone.

use crate::fragment::Fragment;

impl Fragment {
    /// A struct fragment with no root reset: it writes fields only, never the whole value.
    pub fn is_plain_struct(&self) -> bool {
        matches!(self, Fragment::Struct(s) if s.meta.reset.is_none())
    }

    /// Whether the fragment carries its own reset (a register's or a composite's).
    pub fn has_reset(&self) -> bool {
        self.reset().is_some()
    }
}
