# A snapshot's tables tell what its writer had, not what it covers
> Summary: A node lacking a part counts it covered only where a snapshot's tables reach it, and they stop at what the snapshot's writer never applied. So a replaced value marked purge on replace can stay in a blind store for good, and a reader may ask for a part nobody has, as it also does for an expiring write that was replaced.
> Priority: normal
> Tags: engine, sync, retention, spec, purge

**A marked value that stays.** A blob carries a replaced marked delta beside a live one. Every cover drops the delta at the nodes that read it. It strips from the commit's blobs only while a held snapshot reaches it by its tables (spec/sync-judgement.md §3 Per blob, engine `strip_due`), so that a node lacking the part counts it covered. `Frontiers` stop at the first write of the session the snapshot's writer has not applied (spec/crdt.md §8): a write received late (run: the delta drops and does not strip, not when the write arrives, nor at the next replace), or one purged and forgotten (read; a hole at every node).

**A cover written before its commit.** Snapshot Y covers the write X that had replaced part of commit C, but Y's writer never held C, so Y names nothing of C. Nodes drop X. A reader joining later holds Y and C without its replaced part, and counts that part as missing though nobody has it. Reads agree; it asks in vain for one pass. Needs an engine test with such a writer. Rejected: Y naming every source X named (grows with history); keeping X beside Y (depends on order).

**An expiring write, replaced and covered before anyone else held it** (by reading; no test). No snapshot reaches an expiring delta, so whoever gets its header counts the body as missing and asks for it. The ask ends after a pass; until then that node's snapshots reach nothing later of the same session. It needs a cover that can vouch for an expiring delta it does not carry.

Nobody has to misbehave for any of these: a late or purged write, or a writer that lacks a commit, is enough.

**To decide, in the spec**: by what a node that lacks a part knows that a cover dropped it, where the snapshot's tables do not reach it. Stripping sooner, with nothing else changed, leaves each such node asking for what nobody has. Two ways: a cover knows which bodies it drops, so it could vouch for a marked part by name rather than by a counter reaching it; or a node lacking a marked part never counts it missing once a snapshot stamped later is held. Settle it with the purge design (issues/purge-history-expiry.md), whose requests need the same strip.
