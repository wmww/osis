# Sync convergence: compaction, purge and deletion
> Summary: Why spec/sync-judgement.md §3-§5 and spec/sync-compaction.md §1 are shaped as they are: each body must, may or must not be held, what covered means, what carries a live write before a delete, purges, deletion markers; rejected designs and limits.

**Principle**: for each body under a unit, every node judges alike, from what it checked, whether it must, may or must not be held. Joining, leaving, compaction and repair after a bad deletion are all this one rule. Most clauses below stop a loop in which one honest node deletes what another logs again. Why judgements are repeated as inputs move: notes/convergence-design.md.

## The rule
- **May hold** is what keeps a compactor's drop and a slower holder's logging from chasing each other.
- **Only the parts the unit's thing may read are compared**, so nodes holding more secrets judge alike. For duplicates the whole set of parts counts, or a holder deletes another's rewrite as a duplicate.
- **Covered means redundant under join**, not inside a snapshot's frontier. So a bad snapshot is harmless and anyone can write another. Judged by frontiers, a gap left by a pruned session makes holders log a dead body for ever.
- **Must hold needs a positive "uncovered".** A node that cannot join a body, or knows of a later snapshot it no longer has, only may hold it. Otherwise an old version's writer and a compactor log and delete for ever.
- **Must not wins over must.** A blob with a dropped part holds nothing and carries nothing, so a purger's rewrite is logged at once beside the purged blob.
- Keep bounds never change what is read. Live state is never lost from a node or a unit.

## Carriers
- **What only one blob holds leaves a unit only once another entry carries it**: a live write, a part that is kept, or one dropped as covered. If none does, a writer logs the snapshot first. A purge never waits: the purge is why it goes.
- **What a node deletes, it would not log itself.** Deleting and needing are one judgement per part. Two places where they differed each looped.
- A writer snapshots before dropping its own live bodies. Otherwise a write made offline could survive in one node's memory of the state alone.
- **Ties** are broken by ID. Two writers with stale views could each delete one of two equal bodies, counting on the other.
- **A purged body waits for its rewrite** where it also held a live write, or a rotation racing the purge could leave the unit without it. At a full store it does not wait: the delete makes the room.

## Purge
- A purge also removes the write from snapshots, and a writer then holding no snapshot there writes one.
- **A purge commit is kept for `ROLE_KEEP`** though the next snapshot covers it. A node that held the purged body and had not seen the purge would otherwise keep the value for good. A node away longer than that misses it, but spreads nothing, as the value is already dead in the state.
- **Blobs of only a header** exist only as lasting headers, where history is promised. The request stays too: taking a bare header as proof of a purge would let any writer hide another's message from new nodes.

## Deletion markers
A store refuses an identical blob for `TOMBSTONE_LIFETIME` after a delete, so a stale relay cannot bring it back. It is a trade of storage against churn: whatever returns is deleted again. Holders need none.

**No timed deletes**: expiry is the only timer a blind store runs by itself. Nothing on the wire asks a node to delete later.

## Rejected
- **A recycle bin at stores**: no boundary, as a writer can already destroy everything by compacting. Nothing lists or restores from it, and it would undo moderation.
- **Leases that lapse unless renewed**: a blind store may be the only copy.
- Judging across clock skew in any other way than waiting `MAX_DRIFT` past a bound before deleting at peers.

## Limits
- A removed writer can delete at a store until the rotation reaches it. Any holder's next pass heals that.
- A hostile current writer can wipe what writers may purge. Write access already allows that.
- Superseded bodies stay at stores until someone with the right to purge them syncs. A departed author's may stay for good.
- Two nodes either side of a bound may delete and log one body again while their clocks differ: once per change of ground.
- A writer that backdates a replacement shortens the history kept of what it replaced. No receiver can tell that from an honest offline edit.
- **Never judged**: entries a node cannot open, and anything as outside the unit while a thing of it holds a part as a header only.
