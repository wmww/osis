# Engine
> Summary: How osis-engine is built: principle, layering, transactions and rollback, derived values (stamps, memos, `Effects`, `Cutoff`, `Quiet`), signature verdicts, where things live, and the index of engine-* notes.

## Principle
The engine is the node's local state, and every read and judgement in it is a function of what it holds (commits, local records, the clock), never of arrival order or of who asked first. So every mutating call is one atomic transaction that undoes cleanly, and every derived value depends on exactly what it read: nothing is invalidated, queued or kept up to date by hand.

## Layering
- osis-engine is the node's local state: identity, clock, writing and reads, receiving and applying, validity, retention, undo, events, role flows and rotation. Sync reads it only through `osis_engine::sync` (notes/sync-facade.md); osis, the sim and tests use it directly (notes/architecture.md).
- The engine calls nothing of sync's: no hook, callback or queue. What sync needs the engine keeps in its own transactions, and sync follows the facade's values by `Effects`.

## Transactions and rollback
- Synchronous, no I/O of its own, time from a `Clock`, randomness injected. Every mutating call is one store transaction (`Engine::run`); events go out after it is durable.
- `Core` is in memory, rebuilt by `apply::load` at open. The commit indexes (`by_aspect`, `by_thing`) find commits and never decide anything alone, since any author's header can list any aspect: what a commit counts for reads its parts valid here (`Meta::valid_at`).
- Every in-memory index is persistent (`engine::maps` over `imbl`'s `OrdMap`/`OrdSet` and `osis_base::flat`'s flattened maps of sets and of maps, the commits index, the held set, `osis_perm::Timeline`): a clone costs a pointer copy per collection, so a mark is a clone and a rollback puts it back; a write under a live clone copies only its path, never a whole value (a growing value is a flattened map or behind an `Arc`). Each index keeps what the running transaction changed (the persisted index's input, `before`, `logged`).
- **Atomic steps.** A local step (`Step`'s variants) applies fully or not at all; a caller catching its error goes on from exactly the state before it. `Tx::step` is the one mechanism (a store savepoint, an `Undoable` stretch and `Core::mark`/`rollback_to`); a failed transaction is the same rollback from its start. The timelines are put back with the held set (`Timelines::restore`): the walk at a mark holds every change before it.
  - What a mark covers is classed per `Core` field in `Core::rollback_classes` (fails to compile on an unlisted field): restored, dropped when anything changed (caches), kept (work lists whose consumer re-checks each entry), or set outside transactions. Debug builds check the classes; a rollback makes the whole index check (`check_index`) due before history ends or a reload.
- **The transaction's end** (`Engine::run` after the caller's function, read unrecorded): flows and closure settle in a loop while members enter (an addendum makes content valid, which may bring more in); invalid bodies drop; destructions and what nothing held needs; then gone lists, covers, carriers, history dates, states stored. Each step is commented where it runs.
- **Own writes at the end never fail the transaction.** An addendum, an answer or a cover that fails is reported (`OwnWriteFailed`) and stays due.

## Derived values
Rule: a value derived from mutable facts depends on exactly what it read (`osis_base::memo`; its module and item docs state each part's contract). What still sits behind hand-keyed caches: issues/derived-state-recomputed.md.

### Stamps
Every container of mutable facts stamps its changes and reads (`memo::Stamps`), its stamps drawn from one process-wide sequence so stamps of different containers compare: the store (rows by key, scans by prefix, a table as its owning catalog row), the blobs the engine holds (`blobs::Cipher`), `Core`'s indexes, the commits index per facet, the held set, `held::Timelines` per read, `memo::Stamped` maps; sync's module state likewise. Time is no container: a derived value keeps an interval (The time inside a judgement). The engine's decoded copies over store rows record the row they stand for, so a write or undo of the row retires them with no drop by hand.
- **Keys and removals.** A key written or removed keeps its own stamp; keys never written since the open share a stamp per hash bucket. Removal stamps are pruned past a bound proportional to what the container holds, each key falling back to its bucket moved to now, so nothing holds a stale value. An `Effects` key moves only where a key it read was written, removed or pruned, else every prune re-judged every follower of an absent row. A removed key never falls back to a bucket stamp a reader saw while it held a value. Rejected: a removal moving its bucket (n/64 judgements per delivery).
- **A rolled-back transaction moves nothing that read the node's state** (`memo::Undoable`): the undoable containers (indexes, commits index, held set, timelines, the engine's store rows) restore every stamp an undone stretch moved, so a reader from before holds, and so does a trial that ran the transaction itself (`Engine::trial`). Each step is a stretch of its own. The sync store is not undoable. The store undoes its own writes, and debug builds check that every key written in an undone stretch was stamped again by that undo, else `Undoable::end` panics naming the container; the indexes are put back by value (`Stamps::restored`): the undo logs every key the stretch moved for their followers, a written key with itself for `Feed`s. Cost: one map entry per key written in a stretch.
- Colliding keys share a stamp (a spurious rerun, never a stale answer). A stamp per row written stays while the row does.
- A prefix first read takes the container's whole stamp: the writes under it before then stamped no prefix.

### The time inside a judgement
- **A step judges at one time.** `Core::time` is a `memo::Clock` holding the writer's time: each writer step (`run`, a follow, a timer, sync's `set_now`, `Osis::locked`) sets it to the wall clock first (`Engine::step_to_now`). A read judges under a per-thread scope (`Engine::judging`, through a `View`, `Engine::judged`, `Engine::read` and `Engine::memo`) at the later of the wall clock and the writer's time of the state it reads, and writes nothing: a state showing what the writer did at its time is never judged at an earlier one, even after the wall clock goes back. `Core::now` is that time and the only one engine rules read: expiry, keep bounds, dating, received times, local commits' `ts` (`Core::next_ts`: the HLC reads no clock of its own) all agree within a step, so no step refuses its own act. The raw clock is the `Engine`'s alone (`Engine::wall`), read where a step or read begins and by drivers deciding when to step (`timers_due`, `next_timer`); `Core` holds none, so nothing inside a step can read it. Engine code between steps reads the last step's time (every `osis` call begins a step, `Osis::locked`), so a check made there before a step is an early refusal only: the step's own check at the commit's stamp has the last word (`a_fire_acts_for_a_thing_at_its_stamp`). Test: `step_time::engine_flows_judge_at_one_time_under_a_moving_clock` (every clock moving at each reading, `ManualClock::ticking`).
- A judgement reads the memo clock, never the wall clock, and keeps the interval of times its answer holds over (`reached(t)`: its side of `t`; `until(t)`, `at`, `bound`: from the time read to `t`; `now` alone: that time). A hit needs the judging time inside, so an answer never serves a time it was not judged for, and nothing is stamped as time passes. One that bounds nothing holds at one time only; one that judges by roles at now bounds itself to the horizon (`bound_to_horizon`).
- Wakes: an `Effects` key settled with an interval end ahead registers it in the clock's wake list (`Engine::clock_next`), and is due once the writer's time reaches it; a memo registers none. Design: notes/snapshot-reads-design.md, Time is an input.
- **Roles at now** go through `Core::role_now`, read up to the first `until` the answer followed. Never `role_of(.., now_ts)`; `role_of` is for a fixed ts (a commit's).
- Reads of the current grants are kept per thing until a grant or record changes (`held::Now`).

### `Memo<K, V>`
- `get(k, f)` keeps `f`'s answer while each stamp it read is the one seen: no invalidation, nothing to do on rollback. A failure is not kept. A hit costs a lock per container read, not a lookup per key.
- **Reads at a view** (`memo::Horizon::read`: the view's stamp horizon and every cutoff's keys due at its publish, `Cutoff::freeze`) take an entry only when every stamp it saw is at most the horizon too; what one computes over a newer stamp goes in the memo's slot for that view, never the shared table. Memos and cutoffs are `Sync`, locked per access, and a view's copy of `State` shares them (`share`). `Memo::amend` patches only the entry `held` gave (by generation). Views: `engine::view` (notes/snapshot-reads-design.md).
- No byte bound: answers are small derived values. Big decodes of immutable bytes are not memos (`Core::decoded`, at the record's row stamp, byte-bounded).
- No early cutoff: a memo reading another copies the inner's reads, so every reader of an inner over n inputs holds n reads. Where that costs, put a `Cutoff` row at the fan-in.
- Outside the engine (sim checks, `LocalPeer`, harnesses) a read of an engine is kept with `Engine::memo`, keyed by the engine instance too. Nothing reads a whole-engine change count: ask for the value wanted, read as narrowly as what decides it.

### `Effects<K, V>`
- Work in proportion to change, for an owner that acts on values (sync's verdicts, validity per part): `due` costs the writes since its last call times their readers, never the keys followed. Memos stay pulled; push is `Effects` only.
- **`Verdicts<K, V>`**: an `Effects` whose keys follow a container's keys, given while the owner's held state disagrees with their verdicts (notes/verdicts-design.md; the pend table, `apply::pend`).
- **Why a key went due**: while `costs` records, `Effects::due` counts each due key under `"<effects> <- <cause>"` (the container whose stamp moved, e.g. `index: by_aspect`, `store: catalog kind 1`). The first tool when a judgement re-runs too often.

### Per-key rows
Early cutoff where it pays: follow each key with `Effects` and keep its answer as a `Stamped` row, so a reader moves only when its row does; new keys come from a container's `Feed`.
- **`Cutoff<K, V>`** (`memo/cutoff.rs`) is the general form. Put one at a fan-in (an aggregate over n inputs read by n readers: a memo there costs O(n²) reads per change, a row one), or where a value many followers read moves to equal answers. Adding one: a field on `Core`, a refresh in `Engine::follow`, a test that a follower moves after `follow` alone. The fields on `Core` are declared with the function each keeps and what they spare.
- **No reader holds over a row not refreshed**: rows' stamps are linked to the cutoff (`memo::Lazy`), so a read of a due row does not hold however it is checked, and the reader's rerun refreshes it. A read at a view takes a row only if valid there (stamp at most the horizon, not due at publish, holding at its time) and else derives the key itself, asking the writer to follow it.
- **A row's interval**: every read of a row checks the row's interval at its judging time, so a refresh to the same value that only starts later narrows the row in place, writing nothing (a row reading the time from now on would otherwise move its readers at each refresh); any other change of interval writes the row. Once a clock goes back, every key an `Effects` follows on it is checked again (a row it read may have narrowed since). A refresh is never needed for a right answer; one before readers are checked keeps the cutoff (sync's driver calls `Engine::follow` once per round). A derivation must not read its own cutoff's rows (a thread holding a cutoff's followers that reaches them again panics; another thread's hold is waited for). Rejected: refreshing at each transaction's end (n transactions between sync steps would cost n walks of the sync set).
- Rows go with their thing or commit (`Core::unfollow_thing_rows`, `unfollow_fate`).
- Rejected, general early cutoff for every memo: eager (most memos' keys are many and one-off, and nested memos cannot know to refresh); salsa-style red/green (every memo function in a fixed context; measured, what it would still save is at most about 15% of test time, after fan-in rows remove the copy cost).

### `Quiet`
A follower's fixed point: `memo::writes` is one relaxed atomic bumped per write, so queries between two writes cost one follow plus one that confirms the fixed point.
- **A skip saves work alone**: whether one is taken depends on every thread's writes, so nothing a node holds or answers, and no count a test reads, may depend on it (checked by making skips miss at random: notes/test-harnesses.md, Skips that miss). It rests on a follow at its fixed point writing nothing and an empty store transaction taking no version.
- Relaxed suffices: a write ordered before a check is seen by coherence of the one atomic. Rejected: per-thread or per-engine counts (an engine moves between threads).

### What can be missed, and checks
- A function reading a mutable `Core` field outside these containers, or a copy of store rows that records no read. A new memo's inputs get a stamped container first.
- Debug builds compare a memo hit with a fresh run (`memo::Checks`) at the 1st, 4th, 16th... hit after a read container changed, and at hits 16, 256, 4096... whatever changed; `Effects` and `Cutoff` alike. A debug check reading beside a cache hit runs under `memo::unrecorded`.
- A verdict reads through `engine::judge::Judge`, a view holding only stamped reads and the clock, so a missed read does not compile in its text (notes/verdicts-design.md); memos and other `Effects` still take `Core`.
- Coarse reads: whole-container reads are exact where the container is one value and coarse elsewhere (a stored aspect state row, a whole timeline). Key access is global but a keyless grant's cycle lies in one component, so timelines re-judge only changed components.

## Signature verdicts
A signature check is a function of immutable bytes (key, digest, signature), so it is no memo: it runs once where the bytes enter, and its verdict (`osis_commit::Signed`, a hash of the three) is kept beside them.
- `apply::signature` is the one door. A verdict is made only by a check or by the signing node (`Built::signed` verifies its own signature once before anything leaves: a faulty Ed25519 signature can leak the key), and read back (`Signed::from_kept`, tools/policy.py `kept_verdicts`) only from where this node kept one: a held commit's record head and a pending copy's row.
- It answers only for exactly the bytes and key it hashes; whether that key may sign is validity's question. A kept verdict is trusted as the store is (notes/local-store.md).

## Where things live
`core/engine/src`; each file's doc comment says what it holds. `engine/` (`Engine`, `Core`, `Tx`, writing, reads, index maps, held set, local records, blobs, large values, `refs.rs`); `apply/` (ingest, examine, late parts, load, waits, joins, validity); `retention/`; `undo/`; `identity/`, `events/`; `ephemeral/`; `per_unit/` (a thing's units, bodies and wraps, certificates, unread holding); `sync/` (the facade); `flows/`; `rotation/` (including lost access); `local_peer.rs` (`LocalPeer`, notes/test-sim.md); `sides.rs` (notes/disputes.md); `error.rs` (the three error classes, notes/architecture.md).
- Schemas: one per app AK, never from the wire (`register_schema` replaces one of a lower or equal version); they serve undo's typed views and large write-back after a restart.

## The engine-* notes
- notes/engine-store.md: store records and index tables, open.
- notes/engine-apply.md: receiving commits, counters and the HLC, waits, writer-side rules.
- notes/engine-validity.md: re-judging, un-merge, snapshot authority, uncovering.
- notes/engine-retention.md: how bodies drop, covers, the compaction trigger; with notes/engine-retention-dating.md and notes/engine-retention-history.md.
- notes/engine-roles.md: role commits, addenda, epochs, role flows, rotation.
- notes/engine-lost-access.md: losing read access, forgetting, kept copies.
- notes/engine-refs.md: the reference index.
- notes/engine-paged.md: paged state, streamed apply, large values, freed links.
