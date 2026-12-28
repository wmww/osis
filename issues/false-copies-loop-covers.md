# A false copy in a snapshot keeps what that snapshot holds at every node
> Summary: A hostile writer's snapshot that carries another's write with altered content, or an expiring write as a lasting one, is covered by no honest snapshot. So it stays at every node while its writer does, with any replaced write purged on replace that it carries: deleted content stays.
> Priority: normal
> Tags: security, engine, retention, spec, purge

Writer W's entry is `d`; an entry `k` is marked purge on replace. H writes a snapshot of both with a false copy of `d`. W sets `k`: H's snapshot now holds a dead marked write, so W owes a cover (spec/history.md §4), and none covers it, as a cover must hold each live write with the body's payload (§5), or leaves out what ends (spec/crdt.md §8 Values).

Nobody loops on it: a cover that covers nothing is taken back, told once, and tried again only as the bodies of the aspect move (`retention::replace`, `Core::covers_aside`; test: engine `history::hostile::a_false_copy_beside_a_write_purged_on_replace_stops_nobody`, which fails once the value goes). Revoking H ends it.

A user meanwhile reads H's text as the value while the listing shows W's, with nothing saying H changed it (argued).

## What decides the fix
The payload rule changes no read while the author's node is there. It keeps the proof, and the way back to the true text after H's revoke, at every node (run). But once an honest writer compacted, the altered text stands in the author's name after H's revoke too.

Modelled, every sequence of up to six acts over one write:
- **In history the held signed commit decides, without history the copy is H's edit**: nodes read differently as a write leaves history. So whether the commit decides may not change during a write's life.
- **The join alone, always** (no payload rule): no loops, no differing reads, and the smallest rule. The price: without history every node but the author's drops the original under an altered copy, so revoking H no longer heals the thing; and an expired write's lasting copy stays as H's edit.
- The latest snapshot that applied a write decides it, its silence too: holds as well.

It waits on which writes a revoke may cancel (issues/content-rules.md, Larger questions). Ruled out: keeping the original until every admin's node has the replacement (an admin that never returns breaks zero growth). Too narrow: leaving the copy out of the covered test alone; stopping after one cover; letting a cover with another payload cover only at the node that wrote it. The wider question of forged copies: issues/forged-copy-undetected.md.
