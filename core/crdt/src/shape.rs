//! Delta shape checks for writers' rules on typed aspects (spec/permissions.md §3).

use crate::fragment::{Fragment, Map, Slots};
use crate::stamp::Dot;

impl Fragment {
    /// A struct fragment with no root reset (alone or as the only slot of its slots): it
    /// writes fields only, never the whole value.
    pub fn is_plain_struct(&self) -> bool {
        match self {
            Fragment::Struct(s) => s.meta.reset.is_none(),
            Fragment::Slots(Slots { reg: None, slots }) => slots.len() == 1 && slots.values().all(Fragment::is_plain_struct),
            _ => false,
        }
    }

    /// The map this fragment writes, where it writes a map alone: a map fragment, or a single map
    /// slot with no register beside it. Its own reset, if any, is the map's.
    pub fn map_alone(&self) -> Option<&Map> {
        match self {
            Fragment::Map(m) => Some(m),
            Fragment::Slots(Slots { reg: None, slots }) if slots.len() == 1 => slots.values().next().and_then(Fragment::map_alone),
            _ => None,
        }
    }

    /// Whether the fragment carries its own reset (a register's or a composite's).
    pub fn has_reset(&self) -> bool {
        self.reset().is_some()
    }

    /// A map fragment holding only new keyed entries (puts, spec/crdt.md §5.6): no reset of the map or of any
    /// entry, and every entry's dot is one this delta creates (`own`: its source and counter
    /// range), so no write goes into an existing entry. Checkable from the delta alone.
    pub fn is_put_only_map(&self, own: &dyn Fn(&Dot) -> bool) -> bool {
        match self {
            Fragment::Map(m) => m.meta.reset.is_none() && m.entries.iter().all(|(id, e)| own(&id.dot) && e.reset.is_none() && id.key.is_some() && e.frag.is_some()),
            Fragment::Slots(Slots { reg: None, slots }) => slots.len() == 1 && slots.values().all(|f| f.is_put_only_map(own)),
            _ => false,
        }
    }
}
