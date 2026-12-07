# A connected peer that keeps sending without giving what it owes holds waits
> Summary: The stall rule (spec/sync-streams.md §1) bounds a peer that stops answering what it owes, but not one that keeps moving: bytes moving besides the answer (either way) move the stall clock up to a byte bound (tens of MB, at any rate however slow), and a source that pulls from the start again or answers a Pull with `more` without end is never caught up. Either way, while it stays connected S is not heard out at the node, so `wait_synced`, read's repairs and certificate deletes, and duties on heard out wait for it.
> Priority: low
> Tags: security, sync, spec

- **Cause** (by reading, not run): caught up (spec/sync-status.md §1) needs both streams at their ends, and heard out every source caught up; a peer controls whether its own stream ever ends and whether it pulls this side's to the end, while answering everything owed. The stall rule's other-bytes clause moves the clock, bounded by bytes since its last own move, never by time.
- Stated as a limit in spec/sync-streams.md Stalling peers. A hostile peer pays bytes for it, and reconnecting costs it nothing more.
- **Wanted**: a rule by which a source that keeps a stream from its end stops counting for heard out, without letting an honest slow first sync (a large unit over a slow link) be judged so: a bound in work per position reached, not in time.
