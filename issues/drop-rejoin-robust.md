# Dropped bodies coming back: world tests and the remover snapshot
> Summary: A drop a later validity flip undoes counts as never received: the body rejoins from any copy, and with none left is gone at every node alike (notes/engine-validity.md, Flips against dropped data). Its classes are tested only at subsystem boundaries, with no end-to-end world per class; the remover snapshot that would keep content a node wrongly dropped is not built; a mark can linger.
> Priority: normal
> Tags: engine, tests

The rule's pieces (one rebuild path `apply::rebuild`, leftovers as held bodies, the holder logging again, a Want by ID, the rebuild check, held-model as reference) are described in notes/engine-validity.md, notes/engine-retention-purge.md (Leftovers), notes/sync-read.md (Fetching again, Role entries first) and notes/test-harnesses.md (Rebuild check).

- **World tests**: the pieces are tested at their boundaries (read's fake ground, streams' pair, the engine's fallen-snapshot rig). Wanted in osis-sync, one world per class: unread peers deleting a body in the same sync; the remover not holding it; a node without the removal deleting a body logged again; stacked drops (expiry, covers turning invalid).
- **Remover snapshot** (notes/removal.md, Frontiers): the remover compacts the aspects the lowered node wrote before stamping, so its snapshot carries content a node wrongly dropped. Shrinks the frontier only for data whose history may be dropped.
- **Lingering mark**: a body dropped as covered whose covering snapshot turns invalid and then valid again stays marked missing when no node will log it. Reads are right; only the mark stays.

Rejected: deletions final against later removal (a removed or stolen node keeps delete power forever); history kept so drops roll back (no prompt permanent deletion); a writer's compaction vouching for a deletion (still diverges when every writer saw the removal first).
