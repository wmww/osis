# Engine: paged states and large values
> Summary: How the engine keeps big states and big values at work in proportion to change: paging, sequences, streamed apply and readers, large values, freeing the pieces a dropped body linked, repair.

**Principle**: a write costs the pages and chunks it touches, and a read loads what it reads and lets it go. What must still go whole is listed under Whole rewrites.

## Paged state
- **The rule**: every collection of two or more elements whose own bytes pass 3 KB (`PAGE_BYTES`) is paged, at any depth below fields, enum payloads and map entries. List elements are not stepped into. The rest is the skeleton.
- A read loads the pages along its path. A join loads the pages holding the delta's dots, and in a map every record of a key whose read may move.
- **Whole-position writes** (a replace or a removal) read nothing below their position.
- **Writes** rewrite only touched pages and the changed skeleton.
- **What it gives** (release build on a busy machine, ms, median of 9 commits in one session):

| | in pages | in one row |
|---|---|---|
| one insert into a text of 1,000 / 10,000 / 100,000 chars typed in runs of 50 | 9 / 15 / 10 | 6 / 52 / 314 |
| one entry put into a map of 500 / 5,000 | 3 / 2 | 9 / 34 |

So a write is felt without pages from some 10,000 chars or 1,000 entries on.
- **A whole replace goes a page at a time** (`pages::join_reset`): no faster, but a map of 100,000 entries not loaded is replaced holding under 1 MB more, where loading it takes 390 MB.

## Paged sequences
- A paged text or list keeps its placement in a table. It is exact when present. A write it cannot follow removes it, and it is laid out again at the transaction's end.
- **What the stored table gives**: the first insert into a text not loaded takes 12 / 14 ms at 10,000 / 100,000 chars, and 100 / 570 ms where the text is loaded and laid out whole. Later ones in a session pay for keeping it: 10 ms against 3 at 100,000.
- **The work bound**: run on what is loaded, load what the run missed, run again. Go whole only once the runs together cost about a whole pass. Work is counted, not runs, as edits far apart take many cheap ones.

## Streamed apply
Content parts are checked streaming and joined a page at a time, so no part is decoded whole. Only role parts are. The histories are played whole and in pages (tests/it/history/paged.rs).

## Streamed readers
- **Checked once**: a stored record holds only parts checked in full, so later reads decode without checking (`osis_crdt::Checked`, made only by `apply::checked`). Bytes received, pending or parked take the full check.
- **Read at positions** (`apply::PartAt`): a page index per held part finds the leaf pages a question needs, so judging a cover does not grow with the snapshot.

## Whole rewrites
Every rebuild (so also a purge, or a late flip of validity); a collection coming to be paged; `Engine::get` of a whole value. What remains: issues/paged-state-loaded-whole.md.

## Large values
- A `set` over a held large value reuses its equal chunks, so an edit writes and logs the changed chunks and the root. Local CPU stays in proportion to the value.

## Freed links and repair
**No header or snapshot lists the blobs a commit links.** A list would cap a commit's size and show a blind store which pieces belong together. Instead a dropped body's links are what its drop frees.
- A drop puts the body's links in a durable set (`retention/freed.rs`). At each transaction's end a link is kept if a held body or state of the thing still reaches it. Otherwise it is freed: its node is walked, its key wiped, and sync deletes the piece at stores.
- **Judged when the delete is sent, never once at the drop**: a body fetched again or a new reuse in between then keeps the piece with no extra rule.
- **A link is its writer's claim.** A writer can link another thing's piece, so a delete carries what the deleter proved: the **piece salt**, derived from the thing's secret and the blob's key, which the blob's prefix must match.
- Reachability is counted by what moved (`engine/tree_refs.rs`). A link is counted by what opens it, or a link with a wrong key would hide the tree the right one opens.
- A body dropped as invalid frees nothing: a node judging it valid still logs it.
- **Repair** (spec/sync-store.md §1): a co-writer's concurrent reuse can lose a piece. `Engine::relink` then writes the affected positions again. It is an ordinary write, so it overrides an unseen edit of those positions. Not repaired: set elements, map keys, values whose own delta was compacted.

Rejected: counting references at stores, or deleting bottom-up in rounds (both show a blind store the tree's shape); encrypting every reused piece again (cost in proportion to the value).
