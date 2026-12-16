# What the verdict tables leave by hand
> Summary: The verdict tables (notes/engine-verdicts.md) leave three things: read's `relinked` (lost pieces a linker joined, kept as an edge), the transaction's end calling each table's settle at its place rather than one driver iterating them in strata, and may-write's table counted at no n and 10n.
> Priority: normal
> Tags: engine, sync, tests

- **`relinked`** (core/sync/src/read/pieces.rs): a piece already lost that an own body comes to link is queued for repair when its calls turn (`Pieces::acts`), an edge held in memory, not a verdict over the stamped `linked` row: a rollback or restart between the turn and the repair loses it until the piece's calls move again. Direction: the repair is a call of the piece's verdict while an own body links it and it is lost, reconciled against what was repaired.
- **One driver**: `engine::tables` declares the end's tables once, but `end_flows`, `end_drops` and `end_settle` call each settle at its place; the strata order lives in that text. Direction: one loop over the tables in stratum order, the places deleted.
- **May-write at n and 10n**: `retention::replace::wake_covers` has no count test (notes/principles.md, Check scaling).
