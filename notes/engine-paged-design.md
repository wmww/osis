# Engine: what a paged state should be
> Summary: A study, tried for joins and not on main: what made the faults of states held in pages possible, the one rule that would end most of them (a state knows what of it is not loaded, and is never read cut from its root), what a trial of it showed (no dearer, but more code, and not yet right for lists), and the shapes rejected.

**Statement**: storage is invisible. A page is how bytes are kept, and no operation knows of it.

## What is wrong
There is one join, one read and one undo, each on a `Fragment`. What is double is the knowledge of what each of them asks. The engine forecasts which pages an operation will look at (`touched_paths`, `read_needs`, `shows`, `reaches`, `ensure_path`, `op_paths`), loads those, and runs it on what it has. A page not loaded then looks exactly like elements that are not there. So a forecast that leaves something out gives no error: it gives a wrong answer.

The faults found, by what made each possible:

| made possible by | faults |
|---|---|
| **a page not loaded read as absent** (5) | an undo leaving a list absent; a key counted again beside a record in pages; a map whose first page was emptied; references below what was taken out, replaced or hidden by another record; a key that stands by its second record |
| **a part read without what lies above it, or beside it on other pages** (7) | an equal value on two pages counted twice; a case that hides or shows; what lies under an enum without its case; a large value below two levels of pages; a fire under an enum; a reset in a keyed record met in a stream; an entry whose creation a replace took |
| **neither** (6) | the reset by pages not telling the compaction trigger; a failed read taken for a blob not held, and for a body without references; two links to one blob; the class of an ephemeral commit's key note; the test harness forging a snapshot too large for it |

The two failed reads are the first kind one layer down (issues/core-structure.md, an absence read as an answer).

## The shape
1. **A map or set knows which of its dots are loaded**, as a sequence does already (`seq_lin::Partial`). Looking up a dot or key that is not, or finding nothing present while something is not loaded, is noted as a miss and voids the result. The loader loads what was missed and runs the operation again, until nothing is missed (The work bound, notes/engine-paged.md). Nothing forecasts.
2. **A piece is read from its root only**: the path down to it with each case, creation and reset, then a page. What a page adds is the piece's read less the path's own. What other pages hold of the same key or value is a miss, answered by the index.
3. **A join says what it touched**, and that is written back.

**Impossible then**: all of the first kind. Of the second all but the equal value on two pages, which becomes a miss instead of a wrong count. Of the third none.

**No wire change**, and no byte stored more.

## What a trial showed
Joins, removals of a gone delta's writes, resets and the state at a body's positions were built so. Ops, reads by path and undo of ops still forecast, and a join's forecast still says what to write back.

- **Lists did not come out right.** The engine's default tests pass but for one check of work, where the small case halved. Of 150 stories of `any_history_is_the_same_in_pages_large`, 4 fail that pass on main, each with a reference counted too often. The three told shorter are each of a list in pages that a snapshot joins. Untraced. A sequence kept its own way of noting a miss there (`seq_lin::Partial`), bridged to the new one: it should have the same one. A test of osis-crdt fails as well, as its harness does not know the new kind of miss.
- **It is more code, not less**: 800 lines of code for 462, comments and tests left out. The records that note a miss take some 200, and telling a state what is loaded of it 100. The forecasts left to delete are some 300 lines, and ops and reads need something in their place. So at the end it comes to about as much code as now, by guess. **The gain is in faults, not in size.**
- **No count grew but by a constant**, receiving a commit on a map of n entries below a key:

  | at n = 3, 1,000 and 10,000 | pages read before, after | values read for references before, after |
  |---|---|---|
  | an entry set | 0, 1, 1: the same | 14, 58, 58: 6, 7, 7 |
  | an entry removed | 0, 1, 1: the same | 12, 52, 52: 4, 9, 9 |
  | the map replaced | none | 10, 2006, 20006: 10, 2160, 21450 |

- **Runs**: a commit received asked a state in pages twice in all, a removal three times, at 100 entries as at 10,000; a replace and a small value never. A hostile chain of keys, where each dot stands under two, can ask for one more page at each run. What bounds it: once the runs have looked at more pages than the state has, it is loaded whole. That is reasoned, not seen: the chain tried had its dots on few pages and took two runs.

What to know before building it again:
- **`Fragment::reach` goes into an entry** that no other record of its key or dot is read with. It takes along one more write by which the entry is present (a witness), or an entry emptied there would look gone with its key. This alone is what cut the values read, and it stands without the rest.
- **What is loaded belongs to the copy that holds it.** Shared between clones, a debug check that loaded a clone whole told the original that its pages were loaded, and absence was silent again. Only what was missed is shared, and that by the run under way, never between threads.
- **Where the type cannot say "not loaded"**: whether a collection is empty (one in pages counts as there); the records of a sequence walked directly (`Seq::elems`); what is asked outside a run, whose misses nobody reads; taking writes out in place, which walks the pages loaded and no others.

## Rejected
- **Every value in pages, a small one being one page.** It leaves the fault: a second page not loaded is as silent as before. It also costs small values most, as measured with the layout of today, without the tables' own overhead:

  | value | bytes kept whole | in one page | of that, indexes |
  |---|---|---|---|
  | map of 1 | 116 | 256 | 90 |
  | map of 4 | 191 | 601 | 360 |
  | map of 20 | 612 | 2463 | 1800 |
  | set of 4 | 159 | 569 | 360 |
  | list of 4 | 149 | 440 | 241 |

  Without indexes for a single page it is some 50 bytes more a value, and a row in a table of its own.
- **Each operation written over a reader of elements**: the same guarantee, with a reader and its errors passed through all of osis-crdt, and the work of a join no longer in one in-memory pass. A miss that voids the result needs neither.
- **A partly loaded state as a Rust type of its own**: every operation twice, or generic over both. That is the doubling feared, and does not exist today.
