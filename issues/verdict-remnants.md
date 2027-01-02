# What the verdict tables leave by hand
> Summary: Two leftovers of the verdict tables (notes/engine-verdicts.md): the transaction's end calls each table's settle at its place, and may-write's table is counted at no n and 10n.
> Priority: low
> Tags: engine, tests

- **No one driver**: `engine::tables` declares the end's tables, but `end_flows`, `end_drops` and `end_settle` call each settle at its place, so the strata order lives in that text. One loop over the tables in stratum order is no smaller as the acts are now: most settle a whole table in one call, several go round with the node closure or with each other, drops and leaving act at several places, and some acts belong to no table. It pays only once every act takes one key and its verdict, which setting a faulting key aside needs too (issues/local-engine-calls-without-set-aside.md): do both as one. Risk: destructive acts (a drop before the vouch) depend on the order, so declare and check each stratum first.
- **May-write**: `retention::replace::wake_covers` has no count test.
