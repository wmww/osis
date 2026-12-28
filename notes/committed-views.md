# Committed views
> Summary: How reads run beside the writer: a view is the engine's state as one transaction left it, a read is a view and a time, and derived values are shared between views and the writer under one rule. Rejected ways. osis and kit reading on views is not built: issues/ui-thread-waits-on-node.md.

## Principle
A read is a function of one committed state and one time. The writer never changes a committed state: it builds the next one beside it. A reader never writes what the writer judges by. So a read cannot wait on a write.

## The engine's state
- **`State`** (`engine::stamped`) holds every fact a read or judgement reads, in persistent maps, so a copy costs one pointer per field. `Core`'s other fields are the writer's alone.
- Every map value is small, an `Arc` replaced whole, or itself persistent, since a write copies the values beside it. A set per key is one flattened map keyed by (key, member).
- A rollback puts the old copy back.

Most reads are of memory, not the store: applying a commit makes about 320 index reads and 20 store reads. That is why these were rejected:
- keeping the indexes in the store, or views of the store alone;
- copying `Core` per commit (cost in proportion to what is held), or a second `Core` following the writer;
- reading the live maps with a journal of the running transaction: a read the writer overtakes must start again.

## Time is an input
A read judges at a time of its own (`Clock::judging`), the later of the wall clock and its view's. A derived value keeps the interval of times it holds for, so an answer judged before an expiry never serves one after it. Only the writer wakes on time (notes/engine.md, The time inside a judgement).

## Derived values at a view
Stamps come from one sequence, so a view records the point it was published at, its **horizon**. The memos, cutoff rows and decode caches are shared by the writer and every view.

**The view rule**: a derived value is valid at a read when every read it made still holds, every stamp it saw is at most the horizon, and the read's time is inside its interval. A mistake here is silent; `memo/view_sim.rs` checks it at random views and times.

### Who may keep what
- What a reader computes from stamps at most its horizon goes into the shared table, where the writer may use it. Otherwise it is kept for that view only.
- A reader never refreshes a cutoff row or settles an effect. Where a row is due it derives the key itself and asks the writer to follow it.
- A cache keyed by a live stamp follows the same rule.
- Caches kept by hand are not views' to read (issues/derived-state-recomputed.md).
- This holds only while every value a reader reads comes from the view. One live read breaks it.

### Concurrency
Tables lock per access, never across a computation. Two threads may compute one key. Cutoffs must form no cycle. `Effects::due` checks a pruned key's stamp and saves it in two steps, so a write to a followed table from another thread in between would be missed: today nothing writes one so.

## The store view
`StoreView` reads at the last commit (a read transaction in redb), through the same code as the writer. Blob reads take no lock the writer holds. Views share a cache of decrypted pages that the writer never touches. After a shredding commit, erased bytes stay readable in memory until the reads open at the older commit end.

## Engine views
`Engine::view` gives a `View`. Its reads are `Judge` over a view's parts, so there is one implementation: `Engine`'s methods of the same names read a fresh view. Code that steps the node (sync) reads the live state.
