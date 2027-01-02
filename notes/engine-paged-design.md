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
- **Loaded is said once it is**: a page as it is joined, a collection whole after its last page. A read of the store that fails midway leaves a state that is held in part and says so.
- **That all of it is loaded is found, never said**: a page holds the range of its elements, so the pages are the whole where those reach from start to end (`pages::loaded`; `Part::reaches` in osis-crdt). A read that failed midway, and whoever forgets a page, leave it held in part. While it was a mark beside the pages, it was once set before they were read.
- **Nothing made of a part is kept as of the whole**: a placement laid out over the records loaded is for the run that is void.
- **What is loaded belongs to the copy that holds it**, and what was missed to the run under way. Shared between clones, a debug check that loaded a clone whole told the original that its pages were loaded, and absence was silent again.

**Where it does not reach**, as the pages and not the operation are the subject:
- who keeps the pages says so by name (`of_loaded`, `loaded`): a page joined in, a skeleton cut out, sizes, and the writes of a gone delta taken out, which lie on the pages asked for.
- what a join writes back is told by the delta (`Fragment::touched_paths`), not by the join. A page it left out would stay as it was on disk: a write lost, or a value kept that was removed. So a debug build compares all that is loaded with what is stored after each write (`pages::check_written`), in every test and story. What lies outside a delta's own places and still changes: the content of an entry's other records, which yield to a copy under a greater key.
- whether a collection is empty, so that it goes (`Fragment::is_empty`): one held in part is not, until all of it is loaded. Whether it reads as there is asked as all else is.
- a reset and a snapshot go a page at a time over the stored pages, each read below the path from the state's root (`Fragment::spine`, `page_view`). What reads together over pages is found by the index (`reset::read_together`).

## Cost
No byte stored more and no wire change. In memory one pointer per collection, and one branch at a lookup. An operation on a state held in part runs once more for each step it could not know of: an entry set or read by its key runs twice, one on a chain of keys as often as the chain is long, up to the bound (notes/engine-paged.md, The work bound).

`Fragment::reach`, where a join looks, goes into an entry that no other record of its key or dot is read with, and takes it whole elsewhere. It takes along one more write by which the entry is present, or its key would seem to come or go with the change.

## Rejected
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
