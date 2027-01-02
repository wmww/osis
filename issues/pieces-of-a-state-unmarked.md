# A piece of a state looks like a whole one
> Summary: The losses of values in pages by what was assumed each time, where each assumption still stands, and one change, not built, by which an undo would be told what it lacks.
> Priority: normal
> Tags: crdt, engine, tests

## The losses, by the assumption made
1. **What is not in memory is not there.** An undo left a list absent; a key was counted twice beside its other record; a map with an emptied first page read as absent; references below what was replaced or hidden stayed, or went while still read; a key gone though its second record stood; a large value below two levels of pages counted as linked by nobody; a state marked whole before it was read; what an entry and its false copy hold, as writes beside them ended; a record reaching into a page loaded alone; the undo index marked read before it was; failed reads taken for a blob or references that are not there.
2. **A piece can be judged alone.** Equal values on two pages counted twice; an enum's case or an entry's creation, on another page, hides or shows what lies below; a piece's empty places taken for a value purged.
3. **A delta tells which pages its join changes.** A false copy under another key moved what an entry held, and that page was not written. No more: a page is written because a record in it changed (notes/engine-paged-design.md).
4. **What a position was before is told by the writes at it.** An undo did not see another shape above it, nor the moves of other elements; a move taken out in place left out the move before it. These three are in every value, in pages or not.
5. **A page loaded is joined as a write is.** The join settled what two records of one entry held, and one never came to be loaded. No more: a page is put in as it was stored.

## Where they still stand
- **1 and 2**: a stored state held in part says so (`recs::Part`). What is cut from a state does not: `Fragment::reach`, `part_at`, `positions_at`, `Seq::footprint`, `each_piece` and the state an undo joins (`undo::Before`) give a plain `Fragment`, which answers "absent" for what was left out. Which of them may be asked what is kept right by comments, and by hand in `Before::at_places`. Who goes around the mark: `of_loaded` and `loaded`.
- **4**: `undo::kept_before` and `Fragment::remove_gone_at` are shortcuts for a join of all bodies, each with its exceptions.

## A change
**The state an undo joins says what it left out**, by the mark a state in part has: asked past it, it loads more, as an operation on a state does (`pages::ask`), in place of a list of what to read. `at_places`, `found_by_dot` and the exceptions in `kept_before` should go.

What two pieces cover together depends on what is done with them:
- **Pieces of one thing put together** (`Fragment::put_page`) cover what either does.
- **Pieces of several things joined**, as of the bodies an undo reads, cover what each does: a position is known once every body was read there. So a body joins such a state only with what it covers, and one that covers less narrows it.
- **By key** a body covers a key once its records of that key were found, which its dots do not tell (`PageIndex` has none by key). Until a body's pages are found by key, a question by key reads each body whole, as `found_by_dot` has it now.

The pieces cut from one state for a join (`reach`, `positions_at`) need no mark: what they may be asked is the join alone, and `tests_model::reach_holds_the_change` holds them to it.

It would not end the second assumption: a piece marked so still has to be read below its path from the root. Nor the fourth for `remove_in_place`, where only a rebuild is exact.
