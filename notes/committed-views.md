# Committed views
> Summary: How reads run beside the writer: a view is the engine's state as one transaction left it, a read is a view and a time, and derived values are shared between views and the writer under one rule. Rejected ways.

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

## Time
A view is read at one time, so all its answers are of one moment: the later of the wall clock and its publish (`View::now`). A derived value keeps the interval of times it holds for, so an answer judged before an expiry never serves one after it.

**What the writer does on time, it alone does.** An expired body leaves the state by a writer step, never by a rebuild at the reader: two implementations of expiry would have to agree for ever. So a view carries when its writer next acts on the clock, and a read past that waits until it has: nothing is read past its end. No other read waits.

## Derived values at a view
Stamps come from one sequence, so a view records the point it was published at, its **horizon**. The memos, cutoff rows and decode caches are shared by the writer and every view.

**The view rule**: a derived value is valid at a read when every read it made still holds, every stamp it saw is at most the horizon, and the read's time is inside its interval. A mistake here is silent; `memo/view_sim.rs` checks it at random views and times, on threads that stop inside the writer's steps.

### Who may keep what
- What a reader computes from stamps at most its horizon goes into the shared table, where the writer may use it. Otherwise it is kept for that view only.
- A reader never refreshes a cutoff row or settles an effect. Where a row is due it derives the key itself and asks the writer to follow it.
- What a read finds for the writer (a problem to report, a blob that is missing) is queued, and acted on where no step runs, else at the next.
- Caches kept by hand are not views' to read (issues/derived-state-recomputed.md).

### Concurrency
Tables lock per access, never across a computation. Two threads may compute one key. Cutoffs must form no cycle. `Effects::due` checks a pruned key's stamp and saves it in two steps, so a write to a followed table from another thread in between would be missed: today nothing writes one so.

## The store view
`StoreView` reads at the last commit (a read transaction in redb), through the same code as the writer. Blob reads take no lock the writer holds. Views share a cache of decrypted pages that the writer never touches. After a shredding commit, erased bytes stay readable in memory until the reads open at the older commit end.

## Engine views
`Engine::view` gives a `View`: every read the API makes of the engine, commit listings and roles among them. They are `Judge` over a view's parts, so there is one implementation: `Engine`'s methods of the same names read a fresh view. Code that steps the node (sync) reads the live state.

## In osis
Each hold of the node's lock ends by publishing a view (`handle::Shown`), before it tells anybody what it did, so a call reads what it is called for. A read copies the pointer under a lock of its own.

### A watch's reading
All of one `read` is of the view its first read took (`watch::Reading`), so it is of one moment and holds no lock: a write from inside is free, and calls the watch again where it changes an answer.

**No view outlives an erasure.** A view goes on showing what was purged, destroyed or expired since (`Engine::erased`), so there each reading lets go of its own. It reads on by a later one where all it read reads the same there, which is then the moment of all of it; where not, its next read fails and the closure runs again. What was only replaced stays in memory until the reading ends, as nobody was promised more (notes/deletion.md, Two purposes). Rejected: a bound in time, past which a slow reading never ends well; letting go at every write, where a reading of what is often written never ends.

What is given to the closure reads nothing once the reading ended. A reading asks for what the view does not show in two cases: how a thing syncs, where no watch read it of that thing before, and a row at a client's node. Both make the closure run again on a later view.

### What listens
A read of a watch is followed by exactly what it read (`watch.rs`, over `memo::Effects`), so it needs no kind, address or event of its own.
- It is made on a view and handed over with what it read (`Effects::put`). Anything of that written since the view leaves it due, so no write falls between reading and listening.
- The writer, at the end of a hold, names the reads that something moved. It reads none of them: work in proportion to what was written and who read it.
- The dispatcher makes each again on the newest view. Where an answer differs the watch is called, once, and follows nothing until it reads again.
- An end that only a followed answer turns on is a wake of the node's: who hands over such an answer has the writer step, and a step gives the wake anew where the next end changed.
- What an answer reads of the time has to go through `Clock::reached` or `Clock::at`. One read through `Clock::now` holds at that millisecond alone, and is made again at every step.
