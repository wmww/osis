//! What a join did: whether the read may have changed, so the node fires listeners and writes
//! the state back. Which writes died is not reported: it is `Fragment::winners` before and
//! after (spec/crdt.md §4.8).

/// Change summary of one join.
#[derive(Clone, Debug, Default)]
pub struct Changes {
    changed: bool,
    /// Something outside the records of every collection that notes its own did.
    outside: bool,
    /// The join or prune leaves a map dot's records each as it stands, where else each write goes to one of them
    /// (`state::settle_dot`).
    pub(crate) raw: bool,
}

impl Changes {
    pub fn new() -> Changes {
        Changes::default()
    }
    /// Of a union to be settled as a whole.
    pub(crate) fn raw() -> Changes {
        Changes { raw: true, ..Changes::default() }
    }
    /// The state may differ from before the join (a node stores a joined state only then), its
    /// read or only its form (a register slot beside the text it embeds into, §7).
    pub fn is_changed(&self) -> bool {
        self.changed
    }
    /// Adds what another join did (a join done in pieces, spec/crdt.md §8).
    pub fn merge(&mut self, o: Changes) {
        self.changed |= o.changed;
        self.outside |= o.outside;
    }
    /// Whether anything changed but the records of collections kept in pages, which those note (`Fragment::changed_at`).
    pub fn is_changed_outside(&self) -> bool {
        self.outside
    }
    /// `f`, a change of the records of a collection that notes its own (`noted`), or not.
    pub(crate) fn of_records<R>(&mut self, noted: bool, f: impl FnOnce(&mut Changes) -> R) -> R {
        let was = self.outside;
        let r = f(self);
        if noted {
            self.outside = was;
        }
        r
    }
    /// Records that a write landed or went, so the read may have changed.
    pub(crate) fn touch(&mut self) {
        self.changed = true;
        self.outside = true;
    }
    /// `is_changed`, cleared.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}
