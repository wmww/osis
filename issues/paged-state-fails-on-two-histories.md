# An entry a replace took keeps its references where it lies in pages
> Summary: Where one writer replaces a map while another writes into an entry of it, references below that entry stay counted at a node holding them in pages, so a thing nothing names is held for good. Traced, mend known.
> Priority: normal
> Tags: engine, tests

**Story**: B sets `{j: {a, b}}`. A, apart, replaces the map by `{k: 0}`. C, who has not heard, writes a strong at `j.c`. They meet.

C's write is no older than the replace, so it stays in the state, but the entry `j` lost its creation and reads as nothing (spec/crdt.md §5.6): its strong counts no more. `pages::join_reset` counts each page cut from what lies above it, and goes whole only where `Fragment::shows` says that the collection comes to be hidden. `shows` asks that of an enum's case, not of an entry's creation. So the rows have one reference too many:

> references of .. Ak("t:a.0"), Now: what is held less the rows: Delta({(.., Strong): -1}, {})

It holds too long and loses nothing. **Mend**: `shows` is false at an entry without its creation. With that line the story by hand passes, as does the seed that found it (`OSIS_PAGED_START=20838318784 OSIS_PAGED_SEEDS=1`). It is one more rule in a forecast, the kind notes/engine-paged-design.md would remove.

**For whoever works on references**: a count that falls below zero makes the node set a received commit aside as a fault. So wrong rows can show as a commit missing from history, far from their cause. Count a part of a state only as read from its root.

## Beside it: the harness cannot forge a large snapshot
Seed 20838318771 of the same test (`any_history_is_the_same_in_pages_large`), and 1131, fail with `Mismatch("a paged array needs a page sink")`. No state is at fault: it fails in the run without pages too. `forge_snapshot` (core/engine/tests/it/common/mod.rs) encodes with no place for pages, and the story gave it a false copy under a large key. It needs a sink, and its pages sent along.
