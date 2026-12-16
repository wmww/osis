# A freed link to another thing's chunk stays in the set
> Summary: A freed link judged without its bytes whose blob is another thing's piece (a hostile writer's link) is answered 0 and kept by each store (its prefix does not bear the salt), so the store's stream keeps showing it and the row never leaves the set (spec/sync-compaction.md §1: it leaves once the node knows no entry of it).
> Priority: low
> Tags: engine, sync, spec

- Cost: one row per hostile link at each honest writer, while the other thing's chunk lives at a store; the writer's own written links bound it.
- Options: a link leaves the set once every store showing it answered its delete; or the store answers a salt not borne with a code that ends the row.

Not checked since 14071411c1.
