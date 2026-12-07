//! Delta shape checks for writers' rules on typed aspects (spec/permissions.md §3). A delta is
//! never a `Slots` (a writer's refuses it; a snapshot's has two slots or more, of which at most
//! one is a struct or map), so a `Slots` passes neither check.

use crate::fragment::Fragment;
use crate::stamp::Dot;

impl Fragment {
    /// A struct fragment with no root reset: it writes fields only, never the whole value.
    pub fn is_plain_struct(&self) -> bool {
        matches!(self, Fragment::Struct(s) if s.meta.reset.is_none())
    }

    /// Whether the fragment carries its own reset (a register's or a composite's).
    pub fn has_reset(&self) -> bool {
        self.reset().is_some()
    }

    /// A map fragment holding only new keyed entries (puts, spec/crdt.md §5.6): no reset of the map or of any
    /// entry, and every entry's dot is one this delta creates (`own`: its source and counter
    /// range), so no write goes into an existing entry. Checkable from the delta alone.
    pub fn is_put_only_map(&self, own: &dyn Fn(&Dot) -> bool) -> bool {
        matches!(self, Fragment::Map(m) if m.meta.reset.is_none() && m.entries.iter().all(|(id, e)| own(&id.dot) && e.reset.is_none() && id.key.is_some() && e.frag.is_some()))
    }
}

#[cfg(test)]
mod tests {
    use crate::fragment::{Eid, Entry, Fragment, Map, Meta, RegWrite, Register, Slots, Struct};
    use crate::stamp::{Dot, Stamp};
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

    /// Each clause of a put: no map reset, the delta's own dot, a key, content, no entry reset.
    #[test]
    fn put_only_map_clauses() {
        let own = |d: &Dot| d.src == node(1);
        let entry = |frag: bool, reset: Option<Stamp>| Entry { reset, frag: frag.then(|| Box::new(reg(1))), created: Some(st(1, 3)) };
        let map = |meta: Meta, id: Eid, e: Entry| Fragment::Map(Map::new(meta, [(id, e)].into()));
        let put = Eid::new(Dot::new(node(1), 3), Some(Value::Int(7)));
        assert!(map(Meta::default(), put.clone(), entry(true, None)).is_put_only_map(&own), "a put");
        assert!(!map(reset(st(1, 4)), put.clone(), entry(true, None)).is_put_only_map(&own), "a map reset");
        assert!(!map(Meta::default(), Eid::new(Dot::new(node(2), 3), Some(Value::Int(7))), entry(true, None)).is_put_only_map(&own), "another's entry");
        assert!(!map(Meta::default(), Eid::erased(Dot::new(node(1), 3)), entry(true, None)).is_put_only_map(&own), "a key-erased record");
        assert!(!map(Meta::default(), put.clone(), entry(false, None)).is_put_only_map(&own), "no content");
        assert!(!map(Meta::default(), put, entry(true, Some(st(1, 4)))).is_put_only_map(&own), "an entry reset");
        assert!(!reg(1).is_put_only_map(&own));
    }
}
