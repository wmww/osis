# What the verdict tables leave by hand
> Summary: Three leftovers of the verdict tables (notes/engine-verdicts.md): a lost piece's repair counts as made though the engine refused it, the transaction's end calls each table's settle at its place, and may-write's table is counted at no n and 10n.
> Priority: normal
> Tags: engine, sync, tests

- **A refused repair** (`Pieces::acts`, core/sync/src/read/pieces.rs; read, not reproduced) counts as taken once asked. `Engine::relink` writes nothing while a commit pends on the aspect or this node may not write, and then nothing asks again until a linker joins or a restart. Direction: `relink` says whether it wrote, and the piece stays called for while it did not.
- **One driver**: `engine::tables` declares the end's tables, but `end_flows`, `end_drops` and `end_settle` call each settle at its place, so the strata order lives in that text. Direction: one loop over the tables in stratum order, with "set aside until an input it read moves" in place of `Core::covers_aside`, `drops_aside` and the retry of a failed key at every input. Risk: destructive acts (a drop before the addendum that vouches) depend on the order, so declare and check each stratum first.
- **May-write**: `retention::replace::wake_covers` has no count test.
