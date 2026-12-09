//! Delta shape checks for writers' rules on typed aspects (spec/keys.md §4 Boxes). A `Slots` is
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

#[cfg(test)]
mod tests {
    use crate::fragment::{Fragment, Meta, RegWrite, Register, Slots, Struct};
    use crate::stamp::Stamp;
    use crate::testutil::{node, ts};
    use osis_base::Value;

    fn st(n: u8, c: u64) -> Stamp {
        Stamp::new(ts(c), node(n), c)
    }
    fn reset(s: Stamp) -> Meta {
        Meta { reset: Some(s), w: None }
    }
    fn reg(v: i64) -> Fragment {
        Fragment::Register(Register { reset: None, write: Some(RegWrite { stamp: st(1, 1), value: Value::Int(v) }) })
    }

    /// A struct writes fields only without its reset; any other fragment, a struct's `Slots`
    /// included, writes more.
    #[test]
    fn plain_struct_is_a_struct_without_reset() {
        let plain = Fragment::Struct(Struct { meta: Meta::default(), fields: [(1, reg(1))].into() });
        assert!(plain.is_plain_struct());
        assert!(!Fragment::Struct(Struct { meta: reset(st(1, 2)), fields: [(1, reg(1))].into() }).is_plain_struct(), "a reset of the value");
        assert!(!reg(1).is_plain_struct());
        let slots = Fragment::Slots(Slots { reg: Some(Register { reset: None, write: None }), slots: [(plain.encoding(), plain)].into() });
        assert!(!slots.is_plain_struct(), "a struct beside a register slot");
    }
}
