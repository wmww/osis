# A piece of a state looks like a whole one
> Summary: The losses of values in pages by what was assumed each time, where each assumption still stands, and two changes that would make most of them fail loudly or be impossible to write. Neither is built.
> Priority: normal
> Tags: crdt, engine, tests

## The losses, by the assumption made
1. **What is not in memory is not there.** An undo left a list absent; a key was counted twice beside its other record; a map with an emptied first page read as absent; references below what was replaced or hidden stayed, or went while still read; a key gone though its second record stood; a large value below two levels of pages counted as linked by nobody; a state marked whole before it was read; the undo index marked read before it was; failed reads taken for a blob or references that are not there.
2. **A piece can be judged alone.** Equal values on two pages counted twice; an enum's case or an entry's creation, on another page, hides or shows what lies below; a piece's empty places taken for a value purged.
3. **A delta tells which pages its join changes.** A false copy under another key moved what an entry held, and that page was not written.
4. **What a position was before is told by the writes at it.** An undo did not see another shape above it, nor the moves of other elements; a move taken out in place left out the move before it. These three are in every value, in pages or not.

## Where they still stand
- **1 and 2**: a stored state held in part says so (`recs::Part`). What is cut from a state does not: `Fragment::reach`, `part_at`, `positions_at`, `Seq::footprint`, `each_piece` and the state an undo joins (`undo::Before`) give a plain `Fragment`, which answers "absent" for what was left out. Which of them may be asked what is kept right by comments, and by hand in `Before::at_places`. Who goes around the mark: `of_loaded`, `loaded`, and a stored page that is missing is passed over in `pages::join_reset`.
- **3**: `Fragment::touched_paths` is still a forecast. A debug build compares it with what is stored; a product does not.
- **4**: `undo::kept_before` and `apply::remove_in_place` are shortcuts for a join of all bodies, each with its exceptions.

## Two changes
1. **A piece says what it left out**, by the mark a state in part has already: each function that cuts one gives it its `Part`, a join of two covers what both do, and asking past it is an error or loads more. Undo then asks for what it lacks, as an operation on a state does (`pages::ask`), in place of a list of what to read: `at_places`, `found_by_dot` and the exceptions in `kept_before` should go. To settle first: coverage under a join, by dot and by key.
2. **A page is written because it changed.** Every change of a collection's records goes through `Recs` or `Seq`, which can note the dots. The pages of those are written, and `touched_paths` is no longer what decides. Shredding a covered body still needs its positions, so not all of it goes.

Neither ends the second assumption: a piece marked so still has to be read below its path from the root. Nor the fourth for `remove_in_place`, where only a rebuild is exact.
