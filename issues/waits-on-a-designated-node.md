# Holders wait on a writer where a lower role could act
> Summary: Waits the No designated node principle (notes/principles.md) still rules out: a Stranded report not relayed by nodes that do not re-seal, deposits waiting on a writer to promote or clear them (a full budget refuses; junk sections), and an ended link every source refuses; plus focused tests for the reader-built tip add and overlooked re-seal. Role waits the act needs are properties in the spec, not this issue.
> Priority: normal
> Tags: sync, keys, perm

A wait for the role an act needs is fine where that role alone can do it, stated as a property: a writerless thing's departures (spec/keys.md, Departures are covered), a write concurrent with a grant without history (spec/keys.md, No history without history), a purge at another unit's stores (spec/history.md, Prompt). What is left are waits where a node already present could act, or the act is not needed.

## Premises checked
- A node keeping S unread sends no Stranded message and judges no roster (`core/sync/src/stranded.rs`).
- A left-out node opens A **ended** at any holder of A, stores included, by its old epoch's proof, and is served the rotations superseding that epoch (spec/sync-opens.md §6). It cannot deposit there: the head's deposit key moved (spec/sync-deposits.md §1 Who deposits).
- A certificate blob (public key records of holders) is wrapped under a sync roles secret (spec/crypto.md §4 Who wraps under what), so a store can log one.
- Stores serve their deposited entries to readers (spec/sync-streams.md §4 Fill order), and readers apply deposited commits (spec/sync-deposits.md §1): reading needs no promotion.

## Left
- **Relay of a Stranded report** (issues/left-out-holder-waits-for-a-writer.md). Re-seal by any holder of A's epoch is built (spec/keys.md §4 Reader boxes, §14; `rotation::readers`, `Engine::resealer_of`). Left: a receiver that will not re-seal M (a store, a sync holder) logs the holder keys under A as a deposited certificate copy, within the deposit budget, so the report reaches A's readers that never meet M's node.
- **Tip add and overlooked holder** (spec/keys.md §13 Tip add, §14 Overlooked): built for readers by the same re-seal trigger; each wants a focused test, and the tip add a model.
- **Deposit eviction** (spec/sync-deposits.md Deposit budget, Junk sections). Today a full budget refuses (5) until a writer promotes or clears, and a junk-deposited section is cleared by the writer that cannot open it past `DEPOSITS_WAITING`. Proposal: a full budget evicts a held deposit (local policy) in place of refusing; an evicted deposit is no longer shown, so its holders re-offer it (spec/sync-judgement.md §4 Giving a body). A flood then delays deposits only while it lasts (rate and peer budgets bound it). The genuine variant of a junk section stays deposited, is served, and readers of the section open it; it leaves only by eviction. Replaces "Clearing deposits", its must-not-hold mark and the writer-only clearing. The held-model and sync models check no liveness yet (a deposit some holder keeps reaches every reader once floods stop).
- **Ended link every source refuses** (issues/ended-holder-untold.md, A link every source refuses). The role-history end applies only before the join. The redeemer opens K ended by the epoch L's claim gave it and is served the rotation ending L. A join no source took before that rotation can never be logged (L's deposit key is gone), so the redeemer ends the link then too: it drops the join and the link's peers. Unbuilt, unmodelled.
- **Purge at another unit's stores**: no test has a purge reaching another carrying unit's stores once a writer of that unit's thing syncs with them.
