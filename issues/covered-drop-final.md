# A drop under a cover stays when the cover changes
> Summary: A body dropped because a snapshot covers it is not judged again in three cases: the snapshot's writer lacked the commit, the snapshot turns invalid with no copy left, and flips tested only in pieces.
> Priority: normal
> Tags: retention, engine, sync, tests

A face of issues/diverged-while-held.md. Built: a cover that loses a part gives the body back (spec/history.md §5).

- **A cover written before its commit.** Snapshot Y covers the write X that had replaced part of commit C, but Y's writer never held C, so Y names nothing of C. Nodes drop X. A reader joining later holds Y and C without its replaced part, and counts that part as missing though nobody has it. Reads agree; it asks in vain for one pass. Left: the small rule in notes/convergence-design.md (Faces). Needs an engine test with such a writer. Rejected: Y naming every source X named (grows with history); keeping X beside Y (depends on order).
- **A cover that turns invalid with no copy left.** Node 1 loses write while another node grants it read. Its snapshot carries v7; others drop v7's body under it, then judge the snapshot invalid. Nobody holds v7 any more, and all read v4. The rules allow it (spec/validity.md §2.6), but the world driver's reference has no excuse for it (seed 973994985583 at adab5d9f4f; the seed passes now, the rules are the same). Wanted: an excuse computed from the history, or a rule that a cover by a writer whose role is contested is not trusted yet. The same loss takes a node's own write: its body dropped under its own snapshot, that snapshot under a writer's snapshot that falls with the writer's revoke, it is held nowhere, and the node's `wait_synced` ends.
- **Drops that a role change undoes** are tested only at each layer's edge. Wanted in osis-sync, a world each: blind stores deleting a body in the same sync, the revoker not holding it, a node without the revoke deleting a body logged again, stacked drops.

Rejected: deletions that stand against a later revoke (a revoked node keeps the power to delete); keeping history so that drops roll back (no prompt deletion); a writer's snapshot vouching for a deletion (still diverges).
