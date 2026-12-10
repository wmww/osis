# Reads from the last committed state: design
> Summary: Design for issues/ui-thread-waits-on-node.md: the engine's index state in persistent maps, so each transaction's end publishes a committed view for the price of a pointer copy; a read is a function of (view, time) and never writes shared state the writer trusts; derived values carry their reads' stamps and a time interval per clock, checked against the view's horizon, its frozen due set and the read's time; the writer runs on its own wakes. Built: time as an input, the memo's view rule, persistent index state, store views (pieces 1-3, 5); left: engine views, osis and kit (pieces 6-7). Probes, rejected options.

## Principle
A read is a function of one committed state and one time, and the writer never changes a committed state: it builds the next one beside it. A reader never writes what the writer judges by; what it adds to shared derived state is valid for every state its reads hold over, the live one included. So a read cannot wait on a write, and reads cost what they cost today.

Words: a **committed view** is the engine's state as one transaction left it (index state, store view, stamp horizon, event sequence). "Snapshot" is avoided: it is the spec's compaction snapshot. A **read** is a view plus the time it judges at.

## Probes
Counted with a per-thread count of stamped reads and writes by container in `osis_base::memo` (a probe, not kept), two nodes, 50 and 500 small content commits synced, the same at both sizes:
- **Reads are index work, not store work.** An applied commit makes about 337 stamped reads: 19 of the store, 317 of in-memory indexes (131 `ix.commits`, 44 the held set, about 30 timelines). A value `get` makes 9 (2 store); `role_on` plus `roster` 43 (none store); a history page of 10 rows 313 (17 store).
- **A transaction writes few index keys**: an applied commit writes about 20 to 25 in-memory index keys and 11 to 14 store rows.
- **Persistent maps cost no memory at rest** (`imbl` 7, 32-byte keys and values): `OrdMap` holds 92 to 94 B an entry where `BTreeMap` holds 97 to 101, at 1,000 and 100,000 entries. A write with no other version alive copies nothing; a write while another version shares the map copies its path, about 1.5 to 4 KB at 100,000 entries. `imbl::HashMap` holds 3.3 times `std`, so hash maps became ordered maps. Against `immutable-chunkmap` (the same), a hand-written B+tree (110 B, 1.6 KB) and `rpds` (128 B, an allocation per write), `imbl` won. In the engine (sync `memory_per_commit_probe`) flattened `imbl` maps keep 58.8 KB of live heap a commit, as before; bytes allocated rose from about 6.1 to 6.24 MB a commit, freed with the mark.

## Rejected
- **Indexes into the store**, so the store's versioned rows give views for free: every applied commit's 317 index reads would become store B-tree lookups and decodes, and the timelines (most of a role read) do not fit rows.
- **A store view alone**: a value read is 7 index reads to 2 store; a role read touches no store.
- **A copy of `Core` per commit**: O(held) per commit (issues/memory-per-commit.md).
- **A second `Core` following the writer** by replaying its journal: doubles `Core`'s memory.
- **Readers on the live maps plus the in-flight transaction's journal**: only the latest view is readable, so a read the writer overtakes starts again (a read that may never finish), and every index access takes a lock.
- **Reader memos private to each view**: every read after each commit recomputes what the writer already has, though between transactions the writer's entries answer exactly.
- **Readers that never use cutoff rows**: a reader's memo over a row would carry the row's whole derivation's reads and move at every change of them; a row checked by its own stamp and the view's due set keeps early cutoff for readers at O(1) a row.

## The engine's state
`Core` splits in two (piece 4):
- **`State`**: every fact a read or judgement reads: `Indexes`, the held set, `held::Timelines` with `osis_perm::Timeline` inside, `sides`, `schemas`, identity, `sourced_elsewhere` and the other index-like fields. Every map in it is a persistent ordered map, so `State: Clone + Send + Sync` and a clone costs one pointer copy per field.
- **`Work`**: what only the writer touches: the transaction's scratch (`states`, `pages`, `written`, `listed_before`, the stale lists, `waits`), events, sessions, the compaction trigger, every `Effects` and `Feed`, the clock's wakes, followers' state, `reach_log`, test faults.
- Memos, cutoff rows and stamp-keyed caches are shared by the writer and every view, behind locks.

**Map values are small or persistent.** A path copy clones a node's sibling entries, so every map value is small and bounded, an `Arc` of a value replaced whole, or itself persistent. A set or list per key is one flattened persistent map keyed by (key, member): `osis_base::flat`'s `SetMap` and `NestMap`, under the engine's `JSetMap` and `JNested` and in `osis_perm::Timeline`. A per-key count is read from a count map beside it, not by counting.

**Rollback is keeping the old value.** `Core::mark` is a clone of the state and `rollback_to` puts it back; a failed transaction puts back its own start mark. The timelines go back with the held set by value (`Timelines::restore`), so a rollback walks nothing. A write under a mark copies its path once: in proportion to change, about 40 to 100 KB an applied commit at 100,000 entries. Stamps stay outside the maps; `memo::Undoable` restores what an undone stretch moved. The per-transaction set of changed keys the persisted index (`engine/index.rs`) is written from stays.

## Time is an input
- **A clock is a time base** (the engine's wall time; osis-sync's read, store and monotonic status clocks) holding the writer's time, which only the writer sets (`Clock::set`, at the start of each writer step). A read judges at a time of its own, held in a per-thread scope for its duration (`Clock::judging`); every read of the clock on that thread (`until`, `reached`, `at`, `bound`, `now`) sees the scoped time. What a read answers is a function of the state and that time alone, even where that time is before the writer's.
- **A derived value keeps the interval of times it holds over**, per clock it read: `reached(T)` the side of T it is on; a time bounded until T read at t, [t, T); a whole read [t, t+1). An answer's interval is the intersection of its reads'. A hit, a held `Effects` value and a taken row need the judging time inside, so an answer judged before an expiry never serves a judgement after it, and a clock set back needs no special case.
- **Keep and sweep by stamps**: an entry whose stamps hold stays whatever the time; a keeper computed because the entry did not hit at its own time replaces it.
- **The due set is stamp-only**: what a cutoff's link reports, and readers share, is the keys whose stamps moved; each thread checks intervals against its own time.
- **Wakes are the writer's**: an `Effects` key is due when its stamps move or the writer's time leaves its interval; each `Effects` indexes its keys' interval ends and starts, and settling a key with an end ahead registers it in its clock's wake list (`clock_next`). A memo registers no wake, so readers never write the wake list. Blobs are settled by the writer, never by a read.

## Derived values at a view
Stamps come from one process-wide sequence, so stamps of different containers compare. A view records the sequence at its publish (its horizon `h`, `memo::Horizon`).

**A cutoff row is checked by its own stamp.** A row keeps its interval beside its value. Its stamp moves when its value or interval changes, except a refresh to an equal value whose interval only starts later, which narrows the row in place. Each publish freezes every cutoff's due keys into the view (`Due(h)`, `Cutoff::freeze`). A row is valid at (h, t) when its stamp is unmoved and at most `h`, its key is not in `Due(h)`, and t is inside its interval: O(1). At h the row was not due, so its value and interval were h's; unmoved since, they still are or the interval is narrower.

**The view rule.** A derived value is valid at a read (view `h`, time `t`) when every read it made holds now (stamp unmoved, a row valid as above), every stamp it saw is at most `h`, and `t` is inside its interval. The writer's rule is the same less the horizon.

**Who may keep what:**
- A reader's computation whose reads all had stamps at most `h` is valid wherever its reads hold, the live state included: it goes into the shared table, where the writer may take it. One that read a stamp newer than `h` goes only into the memo's slot for that view, checked only by its interval, and dropped once a newer view is published.
- A reader takes a cutoff row only when it is valid at the read; otherwise it computes the row's derivation as a memo and queues the key for the writer to follow. A reader never refreshes a row, settles an `Effects` key or `want`s directly.
- **`Memo::amend` patches only the entry it held** (by generation), leaving an entry a reader kept in between.
- **A cache keyed by a live stamp** (`DecodedCommits`' record stamp, any keyed by `Stamps::stamp`) follows the same rule: a reader uses or fills an entry only at a live stamp at most `h`, else decodes without keeping. The pager's caches are keyed by version (The store view).
- **A prefix first registered** (`Stamps::read_prefix`) takes the container's whole stamp, newer than every write, so such a read is view-only until the next view.
- **Hand-kept caches** become memos first (piece 4): `Now`'s `ways` and `roles` inside `Timelines` (issues/derived-state-recomputed.md). The counted tree reaches are a stamped container in `State` (`tree_refs::Reaches`, persistent per thing) that only the writer counts: their callers (`live_trees`, `relink`) become writer calls.

**Concurrency.** Memo and row tables lock per access, never across a computation: two threads may compute one key (the later keep replaces the earlier). The cycle check is per thread, and another thread's hold is waited for, not taken as a cycle; a cutoff cycle panics, so the cutoffs form a DAG and waits cannot deadlock.

**Admission while the writer commits** is sound: a reader captures each stamp at the read and takes the value from the view, so a write stamped after the capture leaves at worst an entry that fails its next check. This holds only while every value a reader reads comes from the view; anything read live (`Work`, osis-sync's `Inner`, `Now`) breaks it.

## The store view
Built (`osis_store::StoreView`, `BlobView`).
- `Backend::view()`: a read-only handle at the last commit (`BackendView`). redb's is a read transaction (it keeps the pages it sees); the memory backend's rows and blobs are persistent maps, its view a clone. Old rows and blobs stay readable to an open view however the writer deletes them, so the store keeps no reader registry and defers no deletion.
- `Store::view()` takes the backend's view, the root key and top node as committed, the memory overlay (persistent maps) and the store's stamps. `StoreView::read` runs a closure on a `Transaction` over them, so every store read (catalog, tables, the engine's paged states) is one implementation for the writer and views. Its pager never begins (no recovery, no spill rollback); a write on it fails `Misuse` and stamps nothing.
- **The views' cache** (`pager::ViewCache`): decrypted tree nodes and units by (position, version), shared by every view of a store and never touched by its writer, so a reader's fills last past the next publish and no lock is shared with the writer. A version never changes, so an entry serves every view reading it. Emptied when first read at a newer epoch (a shredding commit rotated keys): a shredded version's plaintext outlives the reads open at it only until the next read.
- **Blob reads take no lock the writer holds**: `Ciphertext::view()` (taken between engine transactions) gives a `BlobView`: a `BlobArea`'s store view and memory blobs (a persistent map), osis-sync's views of both its stores (memory part first), with no `engine_tx` fallback (the engine commits its blob transaction before its own).

## Publishing and reading
- Every writer step ends by publishing `Arc<View { state, store, blobs, h, due, seq }>` under the node lock, after `run`'s store commit and after a follow or timer that changed `State` or queued events. `osis` keeps the latest under its own short lock.
- **The writer runs on its own wakes.** Today `Osis::locked` runs due work before every read (a due sync wake, expiry commits, `Dispatch::moved`, `carry`, the event drain). Reads off the lock do none of it, so `osis` runs the writer at the node's next wake on a timer of its own, in every `Net` mode: a value past its `expires` stops being readable within a scheduling delay of it (spec/history.md §9).
- **Event sequence.** `osis` numbers events (`l.seq`) under the node lock, stores the view with `seq` = the last number, then sends them: a callback handling event n reads a view with `seq` at least n.
- The read methods (`get_within`, `get_range`, `roster`, `role_on`, `readable_by`, `epochs`, `knows`, `header`, `commit_row`, references, `Engine::memo`'s kept answers and the rest) move to a read on a `View`. `Engine` keeps them as reads of a view of its live state, so tests and the sim read through one implementation.
- **Writes inside reads go:** `usable_role` is a pure read; a typed read's `Mismatch`, an `Unreadable` link, `missed_blob` and reader-asked row keys go into a queue the writer drains; `watch_references` and `listen_commits` are writer calls.
- **Subscriptions and tracked reads register as of their view**, with `since` = the view's `seq` + 1, without the node lock. The dispatcher keeps a short ring of the latest numbered events: a registration whose `since` is within the ring is replayed the ring's events from `since` on against its filter; only one older than the ring gets a `Reread`. So an event dispatched between the view and the registration is never missed and a render never waits. A follow starts from the digest its view read.
- **Latches turn on before they are needed**: when the writer turns on `listen_commits`, `watch_commits` or `watch_references`, it sends `Reread` to every registration made before.

## What an open view holds
Each open view keeps alive the map nodes the writer copied since it began, redb's pages freed meanwhile and its root key. A read call holds its view for the call (a stream takes a view per page), and the view `osis` keeps is the latest, so an open view pins at most what one read call overlaps. A shred commit's old bytes stay readable under the old root key in memory until every read open at that commit ends (memory is out of scope, notes/local-store.md, Units).

## Risks
- **The view rule** is where a mistake is silent. `memo/view_sim.rs` compares reads at random views and times, interleaved with writes, clock moves, refreshes and amends, with a fresh computation over the view's state (it fails with any one view check undone). Piece 6 adds a randomized differential comparing reads on each published view, with the writer parked at random points of its next transaction, against reads on a reopened copy at that commit.
- **Reader cost during a long transaction**: what the writer touched is view-only until it commits. Count view-only entries per read in the differential's world before piece 6.
- **Size**: `Core` has about 200 fields; the `State`/`Work` move is broad but mechanical.

## For Tess
- A shred completes once reads open at it end (What an open view holds): reads last one call. Wording for spec/crypto.md if kept.
- Reads during a sync round show the state before the round until it commits (today they wait and then show the state after).
- Expiry becomes visible within a scheduling delay of the writer's timer, not at the instant a read asks (today a read past an expiry runs the expiry commit first).

## Build plan
Pieces 1-3 are built (time as an input, the memo's view rule, persistent index state), and 5 (store views). The verdicts line built most of the old piece 4: `State` holds the stamped facts, `Judge` reads only `State`, the store's rows and held blobs, and the body readers take `Reads`. So the engine's reads on a view are `Judge` over a view's parts, and what is left of 4 goes into 6. Each piece left lands alone, main green, each named hole with a test failing with its fix undone:
6. **Engine views**: `Engine::view()` publishes a `View` (a `State` copy sharing the writer's memos, cutoffs and clock, a store view, a blob view, the horizon and due set, the writer's time); `Judge` over a view's parts (its blob reads behind a trait both `Cipher` and a view's blobs give); the read methods osis uses on `View`, `Engine`'s same-named methods reading a view of its live state (one implementation); writes inside reads leave them (`usable_role` a pure read; `missed_blob`, diagnostics and reader-asked keys queued for the writer); a read judges at the later of the wall clock and its view's writer time. Writer-side reads (sync's facade, tests) keep `Engine::read`. Tests: reads see one view under concurrent writes; a read on a view runs while the writer is mid-transaction; the read count at n and 10n.
7. **osis and kit**: reads on the latest view under its own lock; events numbered before the view is stored; registration as of the view's `seq` with the event ring and `Reread` past it; latches sending `Reread`; follows from the view's digest. The writer's own wakes are the node's (`Node::next_wake`: the engine's timers and clock wakes, sync's): the driver task runs them, the manual net's run delivers them, and with no runtime (`Net::Off`: nothing runs in the background by contract) a read whose view is past the node's wake runs the writer first. So there is one timer: verdicts' timers piece changes what feeds `next_wake`, never who runs it. Tests: a read returns while a write holds the node lock mid-transaction (fails with reads moved back under the lock); an event dispatched between a tracked read's view and its registration still fires it; a value past its expiry stops being readable with no read or write; the first commit listener hears a commit landing between its view and its latch.
