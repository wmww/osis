# A drop under a cover stays when the cover changes
> Summary: A body dropped as covered is gone for good at the node that dropped it, but what the cover carries can change later (a purge of the write that replaced it, the cover turning invalid, a part the cover never listed arriving), and nothing gives the body back: reads then depend on arrival order (a late purge of a replacer), or valid writes are gone at every node alike. spec/commits.md §5 Covered states the drop as final ("once dropped, a purge that later falls ... restores nothing beyond those copies"). Drops a later validity flip undoes rejoin from any copy, but are tested only at subsystem boundaries.
> Priority: normal
> Tags: retention, engine, sync, held-model, tests, tess-call

A face of issues/diverged-while-held.md.

Under purge on replace and out of history every honest node drops what a valid cover carries, so once the cover changes no node may hold the body to fetch: a fetch rule cannot fix any of these. The rules must say what a changed cover gives back, the same at every node whatever the order. 
## A late purge of a replacer (tess-call)
Found by held-model `props::late_commit_converges_after_repair_large_spec_commits_5` (tools/known_failures.txt). One aspect with purge on replace: A writes "e"; B resets the aspect; S, a snapshot, copies B's reset. The node drops A under S. A purge of B then arrives: S stays held as its leftover without B's reset but still counts as carrying A (spec/permissions.md §5.2), so A is never missing again and the node reads nothing. A node given the purge first judges A against the stripped S, keeps it and reads "e". Held-model and the engine both follow the spec.

**Question for Tess**: what does a purge of B read where B's replacing purged A on replace?
1. Nothing, everywhere: A counts as replaced (and so purged) once B replaced it, whatever later happens to B; the node given the purge first drops A too. Purge on replace keeps its property; "purging brings back what it replaced" does not apply to what purge on replace already erased.
2. "e", everywhere: purge on replace keeps A recoverable (e.g. the cover keeps A's writes as dead copies a purge of B revives; a format change), so the option no longer erases replaced data promptly.

## A cover written before its commit
A part dropped as covered strips under purge on replace while a held valid snapshot reaches it by its tables (spec/sync-judgement.md §2 Per blob). A snapshot lists every commit its writer holds with a part on the aspect (spec/crdt.md §8), so the snapshot Y covering the reacher X normally still reaches the part. Not where Y's writer held X but not yet the commit C: Y lists nothing of C, its holders drop X, and a reader joining later holds Y and C stripped, counting the part never received with no source, for good. The same order leaves the part unstripped where no holder of X writes again (held-model `strip`).

Untested at the engine level: needs a snapshot written while its writer holds a reacher and not the commit. Rejected: Y listing every source X lists (grows with history: a source outlives every commit of it); X kept beside Y until Y reaches all X reaches (order-dependent: a reader may drop X before C arrives).

## Writes gone alike under a cover that turned invalid
A sync differential class (issues/differential-classes.md; a shrunk script from an older build, none failing now). Every node reads an older value than the reference. Shape (rebuild as a hand world): node 3 grants node 1's account write while node 2 grants it read, the roster settling at read. Node 1, writing for a while, snapshots thing 0 carrying v7. Nodes 0 and 3 drop v7's body (and their own later snapshot) as covered, then judge node 1's snapshot invalid. No valid body carrying v7 is left; every node reads v4, the reference (handed every commit whole) v7. The rule allows it (a body dropped under a cover that later turns invalid comes back from any copy, and with none left is gone at every node alike: notes/removal.md; spec/permissions.md §5.2 "A cover is its writer's edit"); the oracle has no excuse. Wanted: an excuse computed from the history (as `lost_writes` does for releases), or a rule that the drop should not happen (a cover from a writer whose role is contested not yet trusted).

## Drops a validity flip undoes: untested end to end
A drop a later validity flip undoes counts as never received: the body rejoins from any copy, and with none left is gone at every node alike (notes/engine-validity.md, Flips against dropped data; the pieces: notes/engine-retention-purge.md Leftovers, notes/sync-read.md Fetching again, notes/test-harnesses.md Rebuild check).
- **World tests**: the pieces are tested at their boundaries (read's fake ground, streams' pair, the engine's fallen-snapshot rig). Wanted in osis-sync, one world per class: unread peers deleting a body in the same sync; the remover not holding it; a node without the removal deleting a body logged again; stacked drops (expiry, covers turning invalid).
- **Remover snapshot** (notes/removal.md, Frontiers): the remover compacts the aspects the lowered node wrote before stamping, so its snapshot carries content a node wrongly dropped. Shrinks the frontier only for data whose history may be dropped.
- **Lingering mark**: a body dropped as covered whose covering snapshot turns invalid and then valid again stays marked missing when no node will log it. Reads are right; only the mark stays.

Rejected: deletions final against later removal (a removed or stolen node keeps delete power forever); history kept so drops roll back (no prompt permanent deletion); a writer's compaction vouching for a deletion (still diverges when every writer saw the removal first).
