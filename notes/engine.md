# Engine
> Summary: How osis-engine is built: the principle, transactions and rollback, values that follow what they read (stamps, memos, `Effects`, cutoffs), one time per step, own writes, signature verdicts, and the index of engine notes.

## Principle
The engine is the node's local state. Every read and judgement in it is a function of what it holds (commits, local records, the clock), never of arrival order or of who asked first. So every mutating call is one atomic transaction that undoes cleanly, and every derived value depends on exactly what it read. Nothing is invalidated, queued or kept up to date by hand.

The engine calls nothing of sync's: no hook or callback. Sync reads it through `Engine` methods, most of them the facade's (`osis_engine::sync`, notes/sync-facade.md), and follows the values they give.

## The engine notes
- Holding data: notes/engine-store.md (records, index), notes/engine-paged.md (large states and values) and notes/engine-paged-design.md (the rule for what of them is not loaded), notes/engine-refs.md (references).
- Judging: notes/engine-apply.md (receiving), notes/engine-validity.md, notes/engine-verdicts.md (the tables), notes/pending.md.
- Dropping: notes/engine-retention.md, notes/engine-lost-access.md, notes/deletion.md.
- Roles and keys: notes/perm.md, The engine.
- What a node holds: notes/node-closure.md. Reads beside a writer: notes/committed-views.md.

## Transactions and rollback
`engine/run.rs` has how work runs: a transaction and its end, a writer step and its, what lands together.

- Synchronous, with no I/O of its own; time comes from a `Clock` and randomness is injected. Events go out once what made them is durable.
- **An engine call lands once** (`Engine::run`, `in_step`): its transactions and those its writer step's end runs are staged and become durable together before it answers. Inside a sync step they land with the step (`Engine::stage`, `land`; notes/local-store.md, Landing).
- `Core` is in memory and rebuilt at open. Its commit indexes only find commits: any author's header can list any aspect, so what a commit counts for reads its parts valid here (`Meta::valid_at`).
- Its collections are persistent maps. A clone costs a pointer copy, so a mark is a clone and a rollback puts it back.
- **Atomic steps**: `Tx::step` is the one way to do something that may fail inside a transaction. A caller catching its error goes on from exactly the state before, unless a store read failed: that fails the transaction (notes/local-store.md, Failed reads).
- **The transaction's work** (`engine/work.rs`): what a transaction notes for its own end to settle is one value (`Work`); a new work list is a field of it. A rollback puts it back with the indexes, timelines, schemas, queued events and `Core::trusted` (`CoreMark`). Nothing else in `Core` is undone, and nothing checks that a new field may be so.

**The transaction's end** settles what the change made due: closure, validity, invalid bodies, what nothing needs, covers, dates. It repeats while a verdict table's input has moved, so no step's place in the order leaves work for a later transaction. It ends because no bytes arrive during it: each round follows a loss of held data, a pending copy taken in, or an owed own commit. Debug builds check that bound.

**The writer step's end** (`Engine::step_end`) runs the acts that need a transaction of their own, while any is due, whatever entry point began the step. No entry point settles by hand.

## Own writes
A commit the node writes unasked (a vouch, a cover, a rotation it owes) is written only at the end of an input: a batch of deliveries, or a whole writer step. Partway through, the verdicts are judged but acts that write wait. Otherwise what a node writes would depend on how its input was cut up. A failure of such a write is reported and stays due, and never fails the transaction.

## Where state lives
A fact or derived value is a private field of the module that owns it, and other modules go through its functions.
- **Indexes**: a module declares its own with `declare::indexes!` and holds them as one field of `Indexes`. The macro gives the commit, the rollback, the stored rows and the index check, so none can leave an index out. One read all over the engine is a field of `Indexes` itself, changed through a token only its owner's module can make (`Sole`, as `Facts`). What a held commit's record gives is filed in one place, `engine/filing.rs`: a caller says what it holds of a part now (`Core::put_meta`), or that the commit goes (`take_meta`), and what the body gave goes with it. What perm reads of a commit is said to have moved there alone, but for its grant writes.
- **Memos and cutoffs**: `declare::derived!`, one field of `Core`, or of `State` where a verdict or a committed view reads them.

## Derived values
A value derived from mutable facts depends on exactly what it read (`osis_base::memo`; its docs state each part's contract). Hand-kept derived state has been the main source of bugs, so use this before any cache or flag of your own. What still sits behind hand-kept keys: issues/derived-state-recomputed.md.

**The promise**: an answer given is the one a fresh computation would give on the state and at the time it is asked at, in a transaction, after an undone one, at a view and after a failed read alike. An act owed is given until it is done, and again if it is undone. The head of `memo/mod.rs` has what carries it and the states an entry may be in. `memo/view_sim.rs` checks it (notes/test-harnesses.md, The memo's promise).

### Stamps
Every container of mutable facts stamps its changes and records its reads (`memo::Stamps`), from one process-wide sequence. The containers are the store, `Core`'s indexes, perm, the blobs held, and sync's module state.
**Use a container that stamps itself**, never a plain map with `Stamps` beside it: a hand call is forgotten on the one path nobody tests. `Stamped` and `StampedSet` are for values written whole, `Stamped::mark` for an index of sets, and `Faced` for rows edited in place: its readers move only as a row's face does.
Keys never written share one stamp, which dropping removal stamps moves, so a reader may run again needlessly, but never keeps a stale answer.

**An undone write is a write**: no stamp ever comes back. A rolled-back transaction moves what read the keys it wrote, and nothing else. Putting the old stamps back would save those runs, but then every stamp made meanwhile, on any thread, must be found and taken out, and one missed is a wrong answer for good. So a computation that writes what it reads and undoes it is never kept.

### Memos
`Memo::get(k, f)` keeps `f`'s answer while every stamp it read stands. There is nothing to invalidate and nothing to do at a rollback. A memo that reads another copies its reads: a memo over n inputs read by n readers costs n² reads per change. Put a cutoff at such a fan-in.

### Effects
`Effects` is for an owner that acts on values: `due` gives the keys whose inputs moved, at the cost of the writes since the last call. `Verdicts` is an `Effects` whose keys follow a container's keys, given until the owner's state agrees with them (notes/engine-verdicts.md).

### Why a key went due
While `costs` records, `Effects::due` counts each key under `"<effects> <- <cause>"`: the first tool when a judgement runs too often.

### Per-key rows
`Cutoff` keeps each key's answer as a stamped row, so its readers move only when the answer does. Use one at a fan-in, or where a value that many followers read moves to equal answers.
- No reader holds over a row that is due: reading it refreshes it. So a refresh is never needed for a right answer, only to keep work small.
- A derivation must not read its own cutoff's rows.

### The time inside a judgement
- **A step judges at one time.** Each step sets `Core::time` from the wall clock first, and every rule reads `Core::now`: expiry, keep bounds, dates, the stamps of local commits. Only the `Engine` holds the raw clock, so nothing inside a step can read another time, and no step refuses its own act.
- A judgement keeps the interval of times its answer holds for, so an answer never serves a time it was not judged for, and nothing is stamped as time passes. Reading `now` alone holds for that instant only: use `reached(t)` or `until(t)`.
- An `Effects` key with an end ahead wakes the node then (`Engine::clock_next`). There are no timers.
- **Roles at now** go through `Core::role_now`. `role_of` is for a fixed time, a commit's.

### Quiet
`memo::writes` counts every stamped write, so a follower that was at its fixed point does nothing until the count moves. The count is process-wide: whether a skip is taken must never change an answer, stored bytes or a count a test reads (notes/test-harnesses.md, Skips that miss).

### What can be missed
- A function reading a mutable `Core` field outside these containers. Give a new input a stamped container first.
- A verdict reads through `engine::judge::Judge`, which offers only stamped reads, so a missed read does not compile. Memos and other effects still take `Core`.
- Debug builds compare kept values with fresh runs (`memo::Kind`; notes/test-harnesses.md, The comparisons).

## Signature verdicts
A signature check depends only on immutable bytes, so it runs once, where the bytes enter (`apply::signature`), and its verdict (`osis_commit::Signed`) is kept beside them. The signing node verifies its own signature before anything leaves, since a faulty signature can leak the key.
