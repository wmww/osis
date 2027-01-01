# Engine: what a paged state should be
> Summary: A study, not built: what made the faults of states held in pages possible, the one rule that would end most of them (a state knows what of it is not loaded, and is never read cut from its root), what that deletes and costs, and the shapes rejected.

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

**Deleted**: the forecasts, some 510 lines with their comments by count (230 in `paging.rs`, 257 in `pages.rs`, 28 in `reset.rs`), each rule of which repeats one of spec/crdt.md. Some 250 would come in their place: that is a guess.

**Impossible then**: all of the first kind. Of the second all but the equal value on two pages, which becomes a miss instead of a wrong count. Of the third none.

**Cost to a small value**: no byte stored and no wire change. In memory one pointer per map or set: `Map` is 96 bytes and `Set` 72, and `Fragment`, sized by `Seq` at 104, stays at 112. One branch at a lookup. Large values keep their pages, and the reset and the snapshot still go a page at a time.

**What must change first**: `Fragment::reach` copies a whole entry where a join writes inside it (`piece_at`, maps). Under this rule that would load the whole collection below for each edit. It has to go down into an entry that no other record of its key or dot is read with, and take it whole elsewhere. That is the rule `read_needs` holds today, moved into the operation it describes.

**Order**: joins first, by themselves, judged by `counts::inside_a_huge_value` and `any_history_is_the_same_in_pages_large`. If either the work or the code grows, stop there. Then reads and ops, then pieces and the reset, then what a join touched.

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
