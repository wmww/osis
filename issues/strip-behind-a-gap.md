# A replaced value marked purge on replace can stay in a blind store for good
> Summary: A blob carrying a replaced marked delta beside a live one is rewritten only once a snapshot's `Frontiers` reach the delta, and a hole in its author's session stops them for good.
> Priority: normal
> Tags: engine, sync, retention, spec, purge

Every cover drops the delta at the nodes that read it. But it strips from its commit's blobs only while a held snapshot reaches it by its tables (spec/sync-judgement.md §3 Per blob, engine `strip_due`), so that a node lacking the part counts it covered and not missing. `Frontiers` stop at the first write of the session the snapshot's writer has not applied (spec/crdt.md §8). So where the commit has another live delta, its blob keeps the old value at blind stores, and new readers fetch it.

- **A write received late** (run): a session's second write sets a marked register and another aspect; a writer holding it without the first replaces the register. The delta drops and does not strip, not when the first write arrives, nor at the next replace: what the first cover dropped leaves the hole.
- **A write purged and forgotten** (read): the hole is in its author's session at every node.

A whole replace of the aspect used to pass such a hole, as a root reset makes every earlier write of its session dead. That went with own replaces (`4f84d80c2d`). Map and sequence edits never had it.

**Direction**: not the old exception. A cover knows which bodies it drops, so it could vouch for a marked part by name rather than by a counter reaching it. Or a node lacking a part marked purge on replace never counts it missing once a snapshot stamped later is held. Settle it with the purge design (issues/purge-history-expiry.md), whose requests need the same strip.
