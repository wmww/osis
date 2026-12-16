# What the verdict tables leave by hand
> Summary: The verdict tables (notes/engine-verdicts.md) leave three things: a lost piece's repair counts as made though the engine refused it, the transaction's end calling each table's settle at its place rather than one driver iterating them in strata, and may-write's table counted at no n and 10n.
> Priority: normal
> Tags: engine, sync, tests

- **A refused repair** (`Pieces::acts`, core/sync/src/read/pieces.rs): the repair of a lost piece is called for by what links it, and counts as taken once asked. `Engine::relink` writes nothing while a commit pends on the aspect or this node may not write, and then nothing asks again until a linker joins, the piece's calls move or a restart. Read from code, not reproduced. Direction: `relink` says whether it wrote, and the piece stays called for while it did not.
- **One driver**: `engine::tables` declares the end's tables once, but `end_flows`, `end_drops` and `end_settle` call each settle at its place; the strata order lives in that text. Direction: one loop over the tables in stratum order, the places deleted.
- **May-write at n and 10n**: `retention::replace::wake_covers` has no count test (notes/principles.md, Check scaling).
