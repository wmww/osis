# One aspect with very many kept writes
> Summary: On a chat of a million messages a write and its arrival are flat, but a purge by author is one huge transaction, some changes read every body, and opening reads every commit.
> Priority: low
> Tags: engine, perm, performance

A face of issues/work-grows-past-change.md. Flat and tested: engine `scale::long_aspect_writes_are_flat` and its neighbours. A removal's list over such an aspect: issues/removal-list-cost.md. Opening: issues/start-cost-grows-with-held.md.

In order of damage:
1. **A purge by author is one transaction under the engine's lock**, at tens of KB of memory per delta. A flood of ten million messages cannot be purged so. Doing it in pieces needs a cursor per request that survives a restart, and reads and watches that see it half done.
2. **An aspect written in parts** (a map, a list) reads every body when a role change brings writes back or a winner falls. It needs an index from a write to the bodies it superseded.
3. **A hostile admin's changes** that bring R named purge requests back cost every node R in one transaction, again and again.
4. Store writes per message grow with the aspect, though stored size does not. CPU per message grows while filling and is flat after a reopen: unexplained.

Not checked since f14d35bf71.
