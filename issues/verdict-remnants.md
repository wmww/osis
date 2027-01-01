# What the verdict tables leave by hand
> Summary: Three leftovers of the verdict tables (notes/engine-verdicts.md): a lost piece's repair refused for want of a role or key is not asked for again, the transaction's end calls each table's settle at its place, and may-write's table is counted at no n and 10n.
> Priority: normal
> Tags: engine, sync, tests

- **A refused repair** (`Engine::relink`; read, not reproduced): one that waits for a commit, a setting or a fork's side is made after, but one refused as this node has no write now, or no key to write under, is made only once another body comes to link the piece, or after a restart. Both come back by role commits. Direction: what it waits on as a stamped read of the piece's judgement in sync, so that no large value is read again at each input meanwhile.
- **One driver**: `engine::tables` declares the end's tables, but `end_flows`, `end_drops` and `end_settle` call each settle at its place, so the strata order lives in that text. Direction: one loop over the tables in stratum order, with "set aside until an input it read moves" in place of `Core::covers_aside`, `drops_aside` and the retry of a failed key at every input. Risk: destructive acts (a drop before the vouch) depend on the order, so declare and check each stratum first.
- **May-write**: `retention::replace::wake_covers` has no count test.
