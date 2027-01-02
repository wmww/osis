# Engine: why a paged state says what of it is not loaded
> Summary: What made the faults of states held in pages possible, the one rule that ends most of them (a state knows what of it is not loaded, and what missed something is void), what it costs, where it does not reach, and the shapes rejected.

**Statement**: storage is invisible. A page is how bytes are kept, and no operation knows of it.

## The faults
While the engine forecast which pages an operation would look at, a page not loaded looked exactly like elements that are not there. A forecast that left something out gave no error: it gave a wrong answer, and that has lost data for good. By what made each possible:

| made possible by | faults |
|---|---|
| **a page not loaded read as absent** (5) | an undo leaving a list absent; a key counted again beside a record in pages; a map whose first page was emptied; references below what was taken out, replaced or hidden by another record; a key that stands by its second record |
| **a part read without what lies above it, or beside it on other pages** (7) | an equal value on two pages counted twice; a case that hides or shows; what lies under an enum without its case; a large value below two levels of pages; a fire under an enum; a reset in a keyed record met in a stream; an entry whose creation a replace took |
| **neither** (6) | the reset by pages not telling the compaction trigger; a failed read taken for a blob not held, and for a body without references; two links to one blob; the class of an ephemeral commit's key note; the test harness forging a snapshot too large for it |

The two failed reads are the first kind one layer down (issues/core-structure.md, an absence read as an answer).

## The rule
- **A collection held in part knows what of it is loaded** (osis-crdt `recs::Part`): a map, set or bag its dot ranges and keys, a sequence its dot ranges, a placement its blocks and chunks. Asked for anything else it notes a miss. That is one way for all of them (`osis_crdt::asking`).
- **What missed something is void.** The engine loads what was missed and runs the operation again (`pages::ask`), until nothing is. Nothing says beforehand what an operation will read.
- **A miss nobody asked for is an error**: a look at a state held in part outside `asking` stops a debug build, and fails the transaction or read it happened in (`run::sound`), as a failed read of the store does. So a caller that forgets to ask gets no answer, never a wrong one.
- **The state alone says what of it is loaded**, and whether that is all (`Fragment::held_whole`). It is found from the pages: each holds the range of its elements, and they are the whole where those reach from start to end (`Part::reaches`). A read that failed midway, and whoever forgets a page, leave it held in part.
- **A page is put in, never joined** (`Fragment::put_page`): it is the state's own, as stored. A join settles what the records of one dot hold, so loading the pages of one record would move what another holds, and with it the mark of what is not loaded.
- **A page is written because it changed**: the records of a collection are changed through `recs::Noting` alone, which notes them while they are kept in pages, and a join tells whether anything outside those did (`Changes::is_changed_outside`). Nothing says beforehand what a join will change. A copy notes nothing, so a collection that a copy took the place of is written whole; so is one that a reset or another pass over all of it changes. A state laid out anew starts over (`Fragment::note_nothing`).
- **Writes are taken out where the body that held them holds them** (`Fragment::remove_gone_at`): nothing else of the state is looked at. A pass over all that is loaded would settle entries with others of their dot while what they hold is not loaded, and drop it.
- **A page holds the records of its range whole**: where what a page began with is gone, a sequence's range record can come to reach from the page before into it. Who loads the later page alone would not find it, so the state is laid out anew (`pages::rewrite_set`).
- **The state an undo joins is held in part too** (osis-crdt `before.rs`, osis-engine `undo::before`): known at the positions of the undone delta, from every body that writes there, and at what an undo misses. A page put in adds to what is known. Bodies joined know together only what each was read for. Fields and cases nobody was asked for are one more collection held in part. By key a body is read whole, as its page index has dots alone.
- **Nothing made of a part is kept as of the whole**: a placement laid out over the records loaded is for the run that is void.
- **What is loaded belongs to the copy that holds it**, and what was missed to the run under way. Shared between clones, a debug check that loaded a clone whole told the original that its pages were loaded, and absence was silent again.

**Where it does not reach**, as the pages and not the operation are the subject:
- who keeps the pages says so by name (`of_loaded`, `loaded`): a page put in, a skeleton cut out, sizes.
- who changes a record on the way to what lies below it (`Noting::passing`), or a stamp outside the records without `Changes::touch`, writes nothing back. A debug build compares all that is loaded with what is stored after each write (`pages::check_written`), in every test and story.
- a covered body is shredded where its writes lie, which its positions tell (`StatePages::note_as_changed`): those pages are written again though nothing in them changed.
- whether a collection is empty, so that it goes (`Fragment::is_empty`): one held in part is not, until all of it is loaded. Whether it reads as there is asked as all else is.
- a snapshot goes a page at a time over the stored pages, each read below the path from the state's root (`Fragment::spine`, `page_view`).

## Cost
No byte stored more and no wire change. In memory one pointer per collection, and one branch at a lookup. An operation on a state held in part runs once more for each step it could not know of: an entry set or read by its key runs twice, one on a chain of keys as often as the chain is long, up to the bound (notes/engine-paged.md, The work bound).

`Fragment::reach`, where a join looks, goes into an entry that no other record of its key or dot is read with, and takes it whole elsewhere. It takes along one more write by which the entry is present, or its key would seem to come or go with the change.

## Rejected
- **A reset joined a page at a time**, so that the value it replaces is never held whole. It was a second join, with its own count of references, for maps and sets outside others' elements alone. A map of 1.9 MB stored was replaced with 0.9 MB of heap in place of 42, but takes 45 to be made or laid out anew (Whole rewrites in notes/engine-paged.md), so a node that holds it has room for it.
- **Every value in pages, a small one being one page.** It leaves the fault: a second page not loaded is as silent as before. It also costs small values most, in bytes, without the tables' own overhead:

  | value | bytes kept whole | in one page | of that, indexes |
  |---|---|---|---|
  | map of 1 | 116 | 256 | 90 |
  | map of 4 | 191 | 601 | 360 |
  | map of 20 | 612 | 2463 | 1800 |
  | set of 4 | 159 | 569 | 360 |
  | list of 4 | 149 | 440 | 241 |

  Without indexes for a single page it is some 50 bytes more a value, and a row in a table of its own.
- **Each operation written over a reader of elements**: the same guarantee, with a reader and its errors passed through all of osis-crdt, and the work of a join no longer in one in-memory pass. A miss that voids the result needs neither.
- **A partly loaded state as a Rust type of its own**: every operation twice, or generic over both.
