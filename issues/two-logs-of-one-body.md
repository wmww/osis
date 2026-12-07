# Two nodes each log their own blob of one body and drop the other's
> Summary: A new reader that first holds a member's rotation through the root's kept unit (a per-unit copy) logs its own blob of it under the member's thing unit beside the author's; each node then fetches the other's blob and drops it, keeping its own, so a reader's fetched-and-dropped blobs grow per member.
> Priority: normal
> Tags: sync, tests

`first::what_a_reader_fetches_and_drops_does_not_grow` (tools/known_failures.txt) fails at core/sync/tests/it/first.rs:191, `fetched and not kept: {0: [6 blobs], 2: [2 blobs]} at n, {0: [12 blobs], 2: [11 blobs]} at 5n`.

Checked by a probe listing each unkept blob's commit and every node's entries of that commit (5n members): per member M, M's rotation (`keys.0`, `actor.0`, `secrets.0` on M, by node 0) is held by all three nodes as one per-unit copy under the root's kept unit; under M's thing unit node 0 holds its blob A and node 2 its own blob B of the same body. Node 2 fetched A and holds no entry of it; node 0 fetched B and holds no entry of it. The same holds for one commit carried under every member's thing unit (a `keys.0`/`created.0` role commit on another thing). So both blobs stand, one per node, and neither is the other's duplicate as spec/sync-compaction.md §1 means it (else the higher ID would go at both): each drops the other's as spare (spec/sync-judgement.md §2 Per blob).

Guessed, unchecked: node 2 logs B before pulling A, either because M's thing unit counts its first sync ended from when it was held as a stub (spec/sync-judgement.md §3 Own store: another's body is logged only once S's first sync here ended), or because the duplicate comparison counts the sections it did not open differently in A and B. Which rule fails decides the fix; by Own store node 2 takes A as its log.

Not a face convergence piece 2 (rows and re-judgement) dissolves: both blobs are shown and each node's verdict on the other's (spare) is right by its own log; what is wrong is that two logs exist. If node 2 logs B before judging the A its source shows, it is the first-logging analogue of notes/convergence-design.md point 3 (inputs judged before acting at a source), which today covers deletes and logging again only.
