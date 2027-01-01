# A writer's snapshot can carry a false copy of another's write
> Summary: What a snapshot carries is its writer's word, never compared with the original, so any writer can change, drop or invent another's write with no trace. And a false copy is covered by no honest snapshot, so what that snapshot holds stays at every node, content purged on replace included.
> Priority: normal
> Tags: security, engine, crdt, retention, spec, purge

By spec (spec/validity.md §2.4). One cause with the late write and the loss under a cut snapshot: notes/studies/snapshots.md.
- **A forged value**: where both copies are held, byte order picks one, and the forger can choose a winning one. No API names the author of a write held only in a snapshot, so it shows in reads and never under a name in the history. Nothing below detects an invented write.
- **A false author in `Facts`**: naming itself lets a writer erase an admin's write at nodes holding only the snapshot. Gone with the purge design (issues/purge-history-expiry.md).
- **Deleted content stays**: writer W's entry is `d`; an entry `k` is marked purge on replace. H writes a snapshot of both with a false copy of `d`. W sets `k`: H's snapshot now holds a dead marked write, so W owes a cover (spec/history.md §4), and none covers it, as a cover must hold each live write with the body's payload (§5). An expiring write carried as a lasting one does the same. Nobody loops on it (engine `history::hostile::a_false_copy_beside_a_write_purged_on_replace_stops_nobody`). Revoking H ends it.

## What decides the fix
The payload rule keeps the proof, and the way back to the true text after H's revoke, at every node (run). Once an honest writer compacted, the altered text stands in the author's name after H's revoke too.

Modelled, every sequence of up to six acts over one write:
- **In history the held signed commit decides, without history the copy is H's edit**: nodes read differently as a write leaves history.
- **The join alone, always** (no payload rule): no loops, no differing reads, the smallest rule. The price: without history every node but the author's drops the original under an altered copy, so revoking H no longer heals the thing; and an expired write's lasting copy stays as H's edit.
- The latest snapshot that applied a write decides it, its silence too: holds as well.

It waits on which writes a revoke may cancel (issues/content-rules.md, Larger questions). Ruled out: keeping the original until every admin's node has the replacement (an admin that never returns breaks zero growth); judging a snapshot by the original where it is held, as reads then depend on that. Too narrow: leaving the copy out of the covered test alone; stopping after one cover; letting a cover with another payload cover only at the node that wrote it.
