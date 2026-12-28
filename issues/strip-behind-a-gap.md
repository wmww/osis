# A replaced value marked purge on replace can stay in a blind store for good
> Summary: A blob carrying a replaced marked delta beside a live one is rewritten only once a snapshot's `Frontiers` reach the delta, and a hole in its author's session stops them for good. Its blob then keeps the old value at blind stores, and new readers fetch it.
> Priority: normal
> Tags: engine, sync, retention, spec, purge

Every cover drops the delta at the nodes that read it. It strips from the commit's blobs only while a held snapshot reaches it by its tables (spec/sync-judgement.md §3 Per blob, engine `strip_due`), so that a node lacking the part counts it covered. `Frontiers` stop at the first write of the session the snapshot's writer has not applied (spec/crdt.md §8): a write received late (run: the delta drops and does not strip, not when the write arrives, nor at the next replace), or one purged and forgotten (read; a hole at every node).

Direction: a cover knows which bodies it drops, so it could vouch for a marked part by name rather than by a counter reaching it; or a node lacking a marked part never counts it missing once a snapshot stamped later is held. Settle it with the purge design (issues/purge-history-expiry.md), whose requests need the same strip.
