# A drop under a cover stays when the cover changes
> Summary: What a cover carries can change after a body dropped under it (the cover turning invalid, a part the cover never listed arriving): left are a part a cover written before its commit leaves never received with no holder, writes gone alike under a cover turned invalid (an oracle excuse), and drops a validity flip undoes tested only at subsystem boundaries. A strip of the cover (a late purge of a replacer) gives the body back (spec/history.md §5 Covered).
> Priority: normal
> Tags: retention, engine, sync, tests

A face of issues/diverged-while-held.md.

## A cover written before its commit
A part dropped as covered strips under purge on replace while a held valid snapshot reaches it by its tables (spec/sync-judgement.md §3 Per blob). A snapshot lists every commit its writer holds with a part on the aspect (spec/crdt.md §8), so the snapshot Y covering the reacher X normally still reaches the part. Not where Y's writer held X but not yet the commit C: Y lists nothing of C, its holders drop X, and a reader joining later holds Y and C stripped, counting the part never received with no source: asked for through one pass, then unanswered (spec/sync-judgement.md §4 Asked by ID). Reads agree; left is the small rule of notes/convergence-design.md Faces (a part not received covered by a snapshot carrying copies stamped with its commit's stamp). The same order leaves the part unstripped where no holder of X writes again (held-model `strip`).

Untested at the engine level: needs a snapshot written while its writer holds a reacher and not the commit. Rejected: Y listing every source X lists (grows with history: a source outlives every commit of it); X kept beside Y until Y reaches all X reaches (order-dependent: a reader may drop X before C arrives).

## Writes gone alike under a cover that turned invalid
Found by the retired sync differential (a shrunk script from an older build; no seed fails on main). Every node reads an older value than the reference. Shape (rebuild as a hand world): node 3 grants node 1's account write while node 2 grants it read, the roster settling at read. Node 1, writing for a while, snapshots thing 0 carrying v7. Nodes 0 and 3 drop v7's body (and their own later snapshot) as covered, then judge node 1's snapshot invalid. No valid body carrying v7 is left; every node reads v4, the reference (handed every commit whole) v7. The rule allows it (a body dropped under a cover that later turns invalid comes back from any copy, and with none left is gone at every node alike: notes/removal.md; spec/validity.md §2.6 "A cover is its writer's edit"); the oracle has no excuse. Wanted: an excuse computed from the history (as `lost_writes` does for releases), or a rule that the drop should not happen (a cover from a writer whose role is contested not yet trusted).

Also seen in the osis world driver at adab5d9f4f (seed 973994985583 of `promises_hold_of_any_history_plain`; its script is in this issue's git history; main's timing passes it): node 0, removed but not yet told, snapshots over node 1's snapshot; nodes 0 to 2 drop their own snapshots' blobs under it; the removal arrives, node 0's snapshot falls, and no node holds the bodies it covered.

## Drops a validity flip undoes: untested end to end
A drop a later validity flip undoes counts as never received: the body rejoins from any copy, and with none left is gone at every node alike (notes/engine-validity.md, Flips against dropped data; the pieces: notes/engine-retention-history.md Leftovers, notes/sync-read.md Fetching again, notes/test-harnesses.md Rebuild check).
- **World tests**: the pieces are tested at their boundaries (read's fake ground, streams' pair, the engine's fallen-snapshot rig). Wanted in osis-sync, one world per class: unread peers deleting a body in the same sync; the remover not holding it; a node without the removal deleting a body logged again; stacked drops (expiry, covers turning invalid).
- **Remover snapshot** (notes/removal.md, Frontiers): the remover compacts the aspects the lowered node wrote before stamping, so its snapshot carries content a node wrongly dropped. Shrinks the frontier only for data whose history may be dropped.

Rejected: deletions final against later removal (a removed node keeps delete power forever); history kept so drops roll back (no prompt permanent deletion); a writer's compaction vouching for a deletion (still diverges when every writer saw the removal first).
