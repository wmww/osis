# Two places take a snapshot's word for more than a value
> Summary: A snapshot whose copy of a write differs from the original keeps content marked purge on replace from ever going, and who may purge a write is read from the author that a snapshot states.
> Priority: normal
> Tags: security, engine, crdt, retention, spec, purge

**What a snapshot is trusted for** (Tess): values, and nothing else. Its writer may write the aspect, so a value in it that differs from what somebody else wrote is that writer's edit, as any: no fault, and nothing to detect. Who wrote something is never taken from a snapshot. The API keeps to that: an author comes from the signed header of a commit held here, and a value known only from a snapshot is in no history (core/engine/src/engine/listing.rs, core/osis/src/commits.rs; read, not run). Two places within do not:

1. **Deleted content stays.** W's entry is `d`; an entry `k` is marked purge on replace. H writes a snapshot of both in which the copy of `d` is another text. W sets `k`. H's snapshot now holds a dead marked write, so W owes a cover (spec/history.md §4). None covers it, as a cover must hold each live write with the body's own payload (§5), so the content that was to go at once stays at every node until H is revoked. An expiring write carried as a lasting one does the same. Nobody loops on it (engine `history::hostile::a_false_copy_beside_a_write_purged_on_replace_stops_nobody`).
   - **Direction**: drop the payload rule. Copies join as any writes do and a cover covers, always. Modelled, every sequence of up to six acts over one write: no loops, no differing reads, and the smallest rule. What it was for, getting the first text back once H is revoked, is not owed: H's edit stands or falls as an edit does.
2. **A snapshot states an author** (`Facts`, spec/crdt.md §8). Where a node holds no header of a write, a purge by its author is judged by the author and the purge-by that snapshots state (spec/history.md §8, Without the header). So a writer that names itself erases a write that only an admin may purge, at nodes that hold the snapshot alone.
   - **Direction**: `Facts` states no author and no purge-by. Goes with the purge design, which judges by headers alone (issues/purge-history-expiry.md, rule 8).

Ruled out: keeping the original until every admin's node has the replacement (an admin that never returns breaks zero growth); judging a snapshot by the original where it is held, as reads then depend on that.
