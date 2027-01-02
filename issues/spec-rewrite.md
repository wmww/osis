# Spec rules that look like special cases
> Summary: Rules of the spec that look like carve-outs, each with the simpler rule one would try and why it fails or is still open. Read before simplifying the rule concerned.
> Priority: low
> Tags: spec

A simpler rule that changes behaviour is modelled first; none under Open is. Other files cite the numbers. What goes with the rebuild of actors is not here (issues/design-pass.md), nor with the purge design (issues/purge-history-expiry.md, What falls away), nor what a map entry is (issues/what-a-map-entry-is.md).

## Open: a simpler rule to try, heaviest first

### Sync
- **28. Pieces shared between commits** (spec/sync-compaction.md §1 Freed links, spec/sync-store.md §1 Repair). An edit of a large value links the old chunks, and a drop deletes chunks nobody links. That takes the freed set, the piece salt, fetching nodes to judge, and Repair. Never deleting a piece while its aspect lives is simpler, but a file edited often grows without end.
  - Simple: a large value's pieces belong to the write that put it. A snapshot passes the link on, an edit writes the whole value anew, and the pieces go with the last held body that carries the write. A piece names its write in its clear prefix, so a store deletes by that.
  - Cost: a small edit of a large file sends, and until compacted stores, the whole file.
  - Some 1,500 lines would go: `retention/freed.rs`, `engine/tree_refs.rs`, the reuse and repair in `engine/large.rs`, most of osis-sync's `read/pieces.rs`. Open: a purge of one write while a snapshot carries it.
- **34. Finding by rounds, each side naming what the other's list lacks** (spec/sync-opens.md §4). Simple: both sides list. Cost: at first contact, bytes for the larger side's units. A server holding very many things would notice.

### Data
- **37. Settings that were in force** (spec/history.md §3 In force, Settings kept, §4 Fetched back). What is in history depends on every setting since the write, so old ones are ordered, kept and fetched back. Simple: the current setting alone judges, and its writer states per entry from when it counts. Cost: of two admins changing it at once, one's interval is lost; and an admin could state an earlier time, which shows again what some nodes still hold.
- **39. Values that end** (spec/crdt.md §4.8 lasting at least as long, §8 Values, spec/history.md §5 Lasts as long). A value with an expiry may lie over a lasting one, so deaths, covers and snapshots all ask how long a write lasts, and an aspect takes a snapshot per end time. Simple: snapshots leave out what ends, and such bodies stay until they do. Cost: an aspect edited often with an expiry holds each edit until then; one granted without history does not see values with an end made before the grant; purge on replace waits for the end.
- **40. Things held for others** (spec/history.md §12 What a held thing needs, Judged at the end of the pass). A node keeps the grants of things outside its closure while something needs them, and judges that only after the exchange that brought them. Simple: take nothing that is not already awaited. Cost: role commits given ahead of what needs them are asked for again, a round trip more. Unchecked: whether everything that arrives early can be asked for.
- **44. Edited messages** (spec/history.md §7 `replaces`): honoring, floors in the field, authors compared, `final`. Simple: an edit is a fire naming the first one, and the app folds the two. Cost: "the last fifty" counts edits too; an edit shows the text of a message to one granted without history who may not read the first.

### Keys
- **19. Retain** (spec/keys.md §13, a fixpoint over actors): keep a copy only through the node's own grant or an actor it reads directly. Tess: it is a promised property.

### Permissions and validity
- **51. Ending a fork by a leave dated back** (spec/validity.md §1.5, 3, §1.8 Giving way). It takes a step in the loop rule, loops settled so opened again, and the one commit a node dates below what it holds. Simple: only an admin outside the fork ends it for everybody, else each user chooses. Two admins of a thing with no third, who revoked each other by mistake, would notice: every node with no side then has to choose.

## Kept: why the simpler rule fails
- **17. Floors** (grants without history). Dropping the rotator's floor from the carry rule lets a hostile writer bring the past back. Comparing by number instead of by floor leaks too: a key of floor 0 made after the grant carries the past.
- **18. Two waits before dropping what was lost** (spec/keys.md §12). An ordinary loss waits a pass, in case the role comes back. A leave waits until every leaver has it. One common wait loses the leave itself, so others keep the leaver on the grants for good.
- **25. Logged again once.** Without a bound, two sides of a fork can delete and log again for ever; with "never", a delete made on a verdict that is later reversed loses the body. Both were modelled (Converge: notes/testing.md, Retired models). A simpler state: any move of a verdict's inputs allows one more time (notes/convergence-design.md).
- **27. Map removals with and without a key.** A role revoke's target must be readable from the delta alone, and its key is a public ID. Elsewhere a key is app content, which must not live on in a tombstone (notes/crdt.md).
- **30. Dropped bodies fetched again.** Asked by ID alone does not do: only readers can answer it, as a blind store does not know which commit an entry is. A write judged invalid and then valid again, its author gone, is often left at a store alone, and is fetched there only because the node keeps a row of what the store shows (osis-sync `a_write_vouched_for_late_comes_from_a_store`).
- **24, 31. Superseded ephemeral parts** (spec/sync-compaction.md §2). Leaving them to snapshots does not do: a snapshot carries no write that expires, so the compaction trigger does not count a body that does (`retention/compact.rs`, `candidates`), and nothing but its expiry ends one. With the rule taken out, a value rewritten every 10 ms under a 1 h expiry holds every rewrite, where it holds 2 (counted). It takes a trigger that counts expiring bodies whose writes are dead and covers them by an expiring snapshot. That would mend two faults of issues/what-ephemeral-means.md too, and about 900 lines would go.

**Of content**, without a number:
- **A purged or expired write that keeps its stamp and loses only its value.** The stamp lives in the body, which a node that never held it lacks, so reads would depend on arrival; a remnant that syncs is a fingerprint of deleted content.
- **A body that drops when the rest of what a node holds reads the same without it.** What makes it redundant can fall; only a snapshot vouches.
- **Purge on replace by stripping the replaced writes from the body.** A stripped delta no longer matches its hash.
- **Dating a body by the next commit on its aspect**, by headers alone. Undo and "the value before" need every write live just before, whichever commit wrote it.
- **One dot form**: commit form alone ends sessions, `Frontiers` and the overlap rule, at some 80 bytes per commit leaving a write in a snapshot, against 40 per session: too much for text.
