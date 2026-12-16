//! What waits on word from peers, or on sync: complete passes and self-removals held elsewhere
//! (`held`), parts asked for (`missing`), entries to open again (`redeliver`), stranded reports
//! (`stranded`).

pub(crate) mod held;
pub(crate) mod missing;
pub(crate) mod redeliver;
pub(crate) mod stranded;
