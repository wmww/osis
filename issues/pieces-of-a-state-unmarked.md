# A piece of a state looks like a whole one
> Summary: The losses of values in pages by what was assumed each time, and where each assumption still stands.
> Priority: normal
> Tags: crdt, engine, tests

## The losses, by the assumption made
1. **What is not in memory is not there.** An undo left a list absent; a key was counted twice beside its other record; a map with an emptied first page read as absent; references below what was replaced or hidden stayed, or went while still read; a key gone though its second record stood; a large value below two levels of pages counted as linked by nobody; a state marked whole before it was read; what an entry and its false copy hold, as writes beside them ended; a record reaching into a page loaded alone; the undo index marked read before it was; failed reads taken for a blob or references that are not there; an undo that did not see a record of its key taken back, as the index has no keys of a part in pages, or a register beside a set.
2. **A piece can be judged alone.** Equal values on two pages counted twice; an enum's case or an entry's creation, on another page, hides or shows what lies below; a piece's empty places taken for a value purged.
3. **A delta tells which pages its join changes.** A false copy under another key moved what an entry held, and that page was not written. No more: a page is written because a record in it changed (notes/engine-paged-design.md).
4. **What a position was before is told by the writes at it.** An undo did not see another shape above it, nor the moves of other elements; a move taken out in place left out the move before it. These three are in every value, in pages or not.
5. **A page loaded is joined as a write is.** The join settled what two records of one entry held, and one never came to be loaded. No more: a page is put in as it was stored.

## Where they still stand
- **1 and 2**: a stored state held in part says so (`recs::Part`). What is cut from a state does not: `Fragment::reach`, `part_at`, `positions_at`, `Seq::footprint`, and `each_piece` give a plain `Fragment`, which answers "absent" for what was left out. Which of them may be asked what is kept right by comments. They are cut for a join alone, and `tests_model::reach_holds_the_change` holds them to it. Who goes around the mark: `of_loaded` and `loaded`.
- **4**: `Fragment::remove_gone_at` is a shortcut for a join of all bodies, with its exceptions.

- **2**: a page of what lies in an entry does not know the entry's other records (issues/a-false-copy-unsettled-in-pages.md).

No mark ends the second assumption: a piece held in part still has to be read below its path from the root. Nor the fourth for `remove_gone_at`, where only a rebuild is exact.
