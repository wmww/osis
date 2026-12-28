//! The node root (spec/sync-set.md §1): the thing the node signs as, whose strongs the node
//! closure starts from.

use crate::engine::{Engine, Mutation, Tx};
use crate::error::Result;
use osis_base::{Strong, Tid, Value};
use osis_crdt::{Op, PathOp};
use osis_schema::core_types as ct;

impl Engine {
    /// Adds `s` to the node root's `holds.0` (spec/data-model.md §8, spec/sync-set.md §1).
    pub fn hold(&mut self, s: Strong) -> Result<()> {
        self.run(|tx| hold_in(tx, s.0))
    }

    /// Removes `s` from the node root's `holds.0`: what only it held leaves the node closure
    /// (spec/sync-set.md §3).
    pub fn unhold(&mut self, s: Strong) -> Result<()> {
        let mut m = Mutation::new();
        m.op(self.core.tid(), &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Remove(Value::Strong(s.0)) })?;
        self.commit(m).map(|_| ())
    }
}

/// The node's first start (spec/sync-set.md §1), in `tx`: its node root, an actor with nothing behind it.
pub(crate) fn first_start(tx: &mut Tx<'_>) -> Result<()> {
    let rec = tx.core.id.record().clone();
    let me = rec.tid();
    let mut m = Mutation::new();
    m.create(rec);
    m.author(me);
    crate::engine::write::commit_in(tx, m).map(drop)
}

/// Writes a strong from the node root's `holds.0` to `t`, in `tx`.
pub(crate) fn hold_in(tx: &mut Tx<'_>, t: Tid) -> Result<()> {
    let mut m = Mutation::new();
    m.op(tx.core.tid(), &ct::HOLDS, PathOp { path: Vec::new(), op: Op::Add(Value::Strong(t)) })?;
    crate::engine::write::commit_in(tx, m).map(|_| ())
}
