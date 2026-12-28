# A freed link to another thing's chunk stays in the set
> Summary: A hostile writer's link to a piece of another thing is never deleted at stores (the piece does not bear this thing's salt), so the row for it never leaves the freed set. One row per such link at each honest writer, while the other thing's chunk lives.
> Priority: low
> Tags: engine, sync, spec

spec/sync-compaction.md §1: a row leaves once the node knows no entry of it. Options: it leaves once every store showing it answered its delete, or the store answers a salt not borne with a code that ends the row.
