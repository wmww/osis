# What a revoke cancels, and compaction had already built on
> Summary: A write can be taken back after others merged it into snapshots and dropped what it replaced. So a cancelled write can leave nothing where an older one stood, and a snapshot that falls takes honest writes with it that nobody holds any more, the author's own included.
> Priority: normal
> Tags: retention, engine, sync, tests, tess-call

Content is asked for three things that pull apart: edits merge whatever part of them a node holds; rewriting grows nothing, so bodies are merged into snapshots and forgotten; and a write can be taken back after others built on it, by a purge, an expiry or a revoke. Nearly every rule past the merge itself repairs the third.

## What is lost
- **A write under a snapshot that falls.** Carol, revoked and not knowing, compacts Erin's honest write. Others drop it under Carol's snapshot, then hear of the revoke. The snapshot falls, and nobody has the write. An author's own write goes the same way: dropped under its own snapshot, that one under a writer's snapshot, and that writer revoked. Seen as seed 973994985583 of the world driver at adab5d9f4f.
  - **Direction**, not modelled: a node keeps its own last snapshot while it holds a live write of its own, as it keeps its own bodies (spec/sync-compaction.md §1 Own bodies; `retention::own_kept_under` leaves snapshots out).
  - The world driver has no excuse for such a loss. Wanted: one worked out from the history.
- **What a cancelled write had replaced.** Mallory's `m` replaces `a`, no history is kept, and the revoke of Mallory cancels `m`. Every node must then read `a`, or somebody revoked could blank values by writes that do not count. A node that took `m` in and dropped `a` fetches it from one that did not. Where every node that held `a` took `m` in first, all read nothing. Mallory can bring that about by reaching the right nodes first. Keeping `a` until nothing can cancel `m` would wait on an admin that never returns.
- **Once a writer has compacted `m`** before hearing of the revoke, it stands, as an edit by that writer would.

**For Tess**: may a write that a valid snapshot carries still be taken back? Today it may, with the losses above. The other way: a snapshot's copy stands for good once its writer had the role then. That ends most of these rules, but two revoked parties together could then write on for ever by earlier dates. No rule gives all: notes/studies/revoke-reach.md.

## Tests wanted
Drops that a role change undoes are tested only at each layer's edge. In osis-sync, a world each: blind stores deleting a body in the same sync, the revoker not holding it, a node without the revoke deleting a body logged again, stacked drops.

Rejected: deletions that stand against a later revoke (somebody revoked keeps the power to delete); keeping history so that drops roll back (nothing is deleted promptly); a writer's snapshot vouching for a deletion (still diverges).
