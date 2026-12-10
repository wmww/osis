# A loose record awaited by a local write stays loose
> Summary: The loose records table's act (`Engine::promote_loose`) runs only inside `reexamine`, which each writer entry point calls by hand; a write that comes to await a loose record without one (a local `hold` of a strong to its thing) leaves it loose until the next ingest or blob.
> Priority: normal
> Tags: engine

Seen: peer 1 keeps u's record loose (a record blob opened, nothing awaiting it), then `Engine::hold(Strong(u))`: the strong awaits u's record (`apply::awaits_record`, `Closure::awaits_record`), the table goes due (`apply::loose_may_be_due`), but nothing runs `reexamine`, so u stays unknown and unheld until some later `ingest`, `learn_records`, `put_blobs` or `release_entry`. The same holds for any other act that runs only in `reexamine` (pend's examinations of what moved outside a transaction).

Cause: `reexamine` is called by hand at the end of chosen entry points (ingest when applied or when loose or walks are due, learn_records, put_blobs, release_entry, follow_locator, open); a local transaction (`Engine::run` from `commit`, `hold`, ...) is none of them. That is the hand-wake pattern notes/verdicts-design.md removes.

Direction: one writer-step end that runs the tables whose acts run outside a transaction (loose records, pend's `reexamine` round) while any is due, so no entry point calls `reexamine` by hand. Test: a record blob opened at a node, then a local hold of a strong to its thing learns the record (fails today).
