# Engine: paged states and large values
> Summary: How the engine keeps big states and big values at work in proportion to change: paging, sequences, streamed apply and readers, large values, freeing the pieces a dropped body linked, repair.

**Principle**: a write costs the pages and chunks it touches, and a read loads what it reads and lets it go. What must still go whole is listed under Whole rewrites.

## Paged state
- **The rule**: every collection of two or more elements whose own bytes pass 3 KB (`PAGE_BYTES`) is paged, at any depth below fields, enum payloads and map entries. List elements are not stepped into. The rest is the skeleton.
- **An operation runs on what is loaded, and says what it missed**: that is loaded and it runs again (`pages::ask`). Nothing else decides what a read, op, join or undo loads (notes/engine-paged-design.md).
- **Whole-position writes** (a replace or a removal) read nothing below their position.
- **Writes** rewrite only the pages whose records changed, and the skeleton if it did.
- Without pages a write is felt from some 10,000 chars or 1,000 entries on.
- **Storage is invisible**: any history reads, references, holds, lists and undoes the same whatever a page holds, down to one element, and without pages. `any_history_is_the_same_in_pages_large` (tests/it/history/paged.rs) tells random stories both ways, texts and lists edited among them, and holds those to the reference model; run it after any change to paging, and first `any_writes_are_the_same_in_pages_large` (engine/pages/tests_any.rs), which joins random writes straight into a state, far more of them a second, but sees no reference and no undo. `what_is_undone_reads_as_before_large` holds undos to the whole history, and references to what is read. The stories' pages are of one element and of a few: no planted fault was found at larger sizes alone, and tests/it/values.rs edits by index at the size kept. Why it is built so: notes/engine-paged-design.md.
- **References count as a read shows them**, so a join compares what it reaches and all that reads with it (`Fragment::reach`): equal keys or values on other pages, an enum's case, other encodings, whether an entry is present.

- **Decoded states are kept between transactions** until about `STATES_MAX` bytes of them were read and written; then all go (`Core::trim_states`). Never within a transaction, which holds what it loaded: an open that rebuilds the index joins every aspect judged otherwise in one, and holds them all. A write into a state let go of reads a page or two again (under 1 ms more, whatever the state's size). Views keep no state, so what the app reads is not affected.

## Paged sequences
- A paged text or list keeps its placement in a table. It is exact when present. A write it cannot follow removes it, and it is laid out again at the transaction's end.
- The stored table serves the first edit of a text not loaded: without it that one lays the text out whole.
- **The work bound**: once the runs before the latest together looked at as many pages as the state has, or at as many rows of placements as about one whole pass does, the state is loaded whole. Work is counted, not runs, as edits far apart take many cheap ones. `counts::edits_in_a_long_text` holds an edit of a text, and one received, to what it touches.

## Streamed apply
Content parts are checked streaming and joined a page at a time, so no part is decoded whole. Only role parts are.

## Streamed readers
- **Checked once**: a stored record holds only parts checked in full, so later reads decode without checking (`osis_crdt::Checked`, made only by `apply::checked`). Bytes received, pending or parked take the full check.
- **Read at positions** (`apply::PartAt`): a page index per held part finds the leaf pages a question needs, so judging a cover does not grow with the snapshot.

## Whole rewrites
Every rebuild (so also a purge, or a late flip of validity); a reset of a collection; a collection coming to be paged; `Engine::get` of a whole value. Replacing a map of 1.9 MB stored so takes 42 MB of heap. A join of the reset a page at a time took 0.9, and was given up (notes/engine-paged-design.md, Rejected). What remains: issues/paged-state-loaded-whole.md.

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
