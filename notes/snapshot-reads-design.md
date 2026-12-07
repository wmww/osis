# Reads from the last committed state: design
> Summary: Proposed design for issues/ui-thread-waits-on-node.md: the engine's index state in persistent maps, so each transaction's end publishes a committed view for the price of a pointer copy; a read is a function of (view, time) and never writes shared state the writer trusts; derived values carry a basis (newest stamp, time interval, through cutoff rows) checked against the view. Probes, rejected options, build plan, the review's findings answered.

Status: a design, not built. The probes live on branch `davit-snapshot-reads` (not landed).

## Principle
A read is a function of one committed state and one time, and the writer never changes a committed state: it builds the next one beside it. A reader never writes what the writer judges by; what it adds to shared derived state is valid for every state its reads hold over, the live one included. So a read cannot wait on a write, and reads cost what they cost today.

Words: a **committed view** is the engine's state as one transaction left it (index state, store view, stamp horizon, event sequence). "Snapshot" is avoided: it is the spec's compaction snapshot. A **read** is a view plus the time it judges at.

## Probes
Counted on the branch (its test memory::snapshot_reads_probe in osis-engine's it; a per-thread count of stamped reads and writes by container in `osis_base::memo`), two nodes, 50 and 500 small content commits synced:
- **Reads are index work, not store work.** Each applied commit makes about 337 stamped reads: 19 of the store, 317 of in-memory indexes (131 `ix.commits`, 44 the held set, 12 `pending`, 11 `retention`, about 30 timelines). A value `get` makes 9 (2 store); `role_on` plus `roster` 43 (none store); `readable_by` plus `knows` 15 (none store); a history page of 10 rows 313 (17 store). The same at 50 and at 500 commits.
- **A transaction writes few index keys.** An applied commit: one transaction, one step, about 20 to 25 in-memory index key writes and 11 to 14 store row writes.
- **Persistent maps cost no memory at rest** (standalone, `imbl` 7 against `std`, 32-byte keys and values, counting allocator): `OrdMap` holds 92 to 94 B an entry where `BTreeMap` holds 97 to 101, at 1,000 and 100,000 entries. A map of small sets: `OrdMap<K, OrdSet>` costs 1.4 times `BTreeMap<K, BTreeSet>` at one member a key, 1.3 at four. A write with no other version alive copies nothing. A write while another version shares the map copies its path: about 3.9 KB the first write after a fresh clone at 100,000 entries, 1.5 KB a write over a run of 1,000 under one clone (2.8 KB and 0.3 KB at 1,000 entries). `imbl::HashMap` holds 3.3 times `std`, so hash maps become ordered maps.

## Rejected
- **Indexes into the store**, so the store's versioned rows give views for free: every applied commit's 317 index reads would become store B-tree lookups and decodes, beside its 19 today, and the timelines (most of a role read) do not fit rows (a role answer moves by cascade, issues/ui-thread-waits-on-node.md).
- **A store view alone**: a value read is 7 index reads to 2 store; a role read touches no store.
- **A copy of `Core` per commit**: O(held) per commit (about 30 KB a held commit a node, issues/memory-per-commit.md).
- **A second `Core` following the writer** (replaying its journal): doubles `Core`'s memory.
- **Readers on the live maps plus the in-flight transaction's journal**: only the latest view is readable, so a read the writer overtakes starts again (a read that may never finish), and every index access takes a lock.
- **Reader memos private to each view**: every read after each commit recomputes what the writer already has, though between transactions every stamp is at most the view's horizon and the writer's entries answer exactly. Private entries are kept only for what a view alone may use (Derived values).
- **Readers that never use cutoff rows** (deriving every row as a plain memo): a simpler rule, but a reader's memo over a row would carry the row's whole derivation's reads (a whole timeline) and move at every change of them; the row's basis (below) keeps early cutoff for readers at one walk per row per write.

## Design

### The engine's state
`Core` splits in two:
- **`State`**: every fact a read or judgement reads: `Indexes`, the held set, `held::Timelines` with `osis_perm::Timeline` inside, `sides`, `schemas`, identity, `sourced_elsewhere` and the other index-like fields. Every map in it is a persistent ordered map (`imbl::OrdMap`/`OrdSet`). `State: Clone + Send + Sync`, and a clone costs one pointer copy per field.
- **`Work`**: what only the writer touches: the transaction's scratch (`states`, `pages`, `written`, `listed_before`, the stale lists, `waits`), events, sessions, the compaction trigger, every `Effects` and `Feed` (cutoffs' followers included), the clock's wakes, followers' state, test faults.
- Memos, cutoff rows and stamp-keyed caches are shared by the writer and every view (behind locks, not `RefCell`/`Cell`).

**Map values are small or persistent.** A path copy clones a node's sibling entries, so a value that grows without bound would make one write cost its siblings' sizes. Every map value is small and bounded, an `Arc` of a value replaced whole, or itself persistent. A set or list per key is one flattened persistent map keyed by (key, member): `JSetMap` (`by_aspect` and the other commit sets) and `JNested` become flattened maps whose per-key read is a range; the `JMap`s holding growing sets or lists (`kept`, `keysets_invalid`, `steps`, `gone`, `snapshots`, `retention`, `boxes_up`, units' `gave`) become `JSetMap`s or `JNested`s. Flattened costs what `BTreeMap` does at rest (Probes).

**Rollback is keeping the old value.** `Core::mark` is a clone of `State` and `rollback_to` puts it back; a failed transaction puts back its own start mark (a `State` write outside `run`, `set_now` or a follow, stays). A write under a mark copies its path once (about 1.5 to 4 KB a key at 100,000 entries, so about 40 to 100 KB an applied commit): in proportion to change, O(depth × node) per key at any size. Stamps stay outside the maps, so the undoable stamps (`memo::Undoable`) restore what an undone stretch moved.

**Deleted:** the journals (`engine/journal.rs`'s logs, marks and `Journaled`), the held set's undo log, `CoreMark`'s per-field lengths and most of `rollback_classes`, `Engine::read`'s mark and rollback around every read, `Tx::reading`'s load-into-`Core`-then-remove. **Kept:** the per-transaction set of changed keys the persisted index (`engine/index.rs`) is written from.

### Time is an input
Today every read starts with `bring_to_now` (sets `Core::time`, settles blobs), and `Clock::until` inserts each deadline it reads into the clock's `ahead`: reads write. Instead:
- **Every read and writer step judges at one time it is given**, held in a per-thread scope for its duration (`memo::at(t, ..)`): a view read at the wall clock when it starts, a writer step (transaction, follow, timer) at the writer's. `until`, `reached`, `at`, `bound` and `now` read that time.
- **A derived value keeps the interval of times it holds over** instead of stamped clock keys: a read of `until(T)` at time t gives [t, T), a whole read of the time (`now` unbounded) [t, t+1); an answer's interval is the intersection of its reads'. A hit needs the judging time inside it. So a read on an idle node past an expiry is judged past it, and an answer judged before an expiry never serves a judgement after it, whoever computed it.
- **Wakes are the writer's.** An `Effects` key (writer only) is due when the writer's time leaves its interval; settling a key with an interval end ahead registers it in the node's wake list, which `clock_next` reads. A memo registers no wake (it is checked at its next hit), so readers never write the wake list, and a reader gone leaves none.
- `settle_blobs` after a commit of unknown outcome runs in the writer before it releases the node lock; a read never settles anything.

**Deleted:** `Clock`'s stamps, `ahead` filled by reads, `Clock::set`'s stamp writes, `bring_to_now`.

### Derived values at a view
Stamps come from one process-wide sequence, so stamps of different containers compare. A view records the sequence at its publish (its horizon `h`).

**A derived value's basis** is its newest stamp and its time interval, through rows: for a memo entry or a cutoff row, the newest stamp among its own reads and its interval, combined with the basis of every cutoff row it read. A row's basis is that of its last derivation (set again when a refresh derives it to an equal answer, though its stamp stays), so it is computed when checked, walking the rows below; a row's computed basis is cached until the next stamp write (as `Lazy::stale`'s due keys are).

**The view rule.** A derived value is valid at a read (view `h`, time `t`) when every read it made holds now (stamp unmoved, a row not due), its basis's newest stamp is at most `h`, and `t` is inside its interval. Holding now means nothing it read changed since; at most `h` means that was before the view, through every row below (a row refreshed to an equal answer after `h` has a newer basis, so a memo over it fails at `h`). The writer's rule is unchanged except time: holds, and its time inside the interval.

**Who may keep what:**
- A reader's computation whose reads all had stamps at most `h` (and took only rows valid at the read) is valid wherever its reads hold, the live state included: it goes into the shared table, where the writer may take it. One that read a stamp newer than `h` (a key the writer wrote since) holds the view's old value under a live stamp: it goes only into the memo's slot for that view, valid there whatever happens later (a view never changes), checked only by its interval, and dropped once a newer view is published. During a long transaction, repeated reads on one view hit the slot.
- A reader takes a cutoff row only when the row is valid at the read; otherwise it computes the row's derivation as a memo (shared or view-only by the rule above) and queues the key for the writer to follow, so a key only readers ask for gets its row at the writer's next step. A reader never refreshes a row, settles an `Effects` key or `want`s directly.
- **A cache keyed by a live stamp** (`DecodedCommits`' record stamp, any other keyed by `Stamps::stamp`) is shared derived state under the same rule: a reader uses or fills an entry only at a live stamp at most `h`; else it decodes without keeping. The pager's node cache is keyed by version, as its unit cache is.
- **A prefix first registered** (`Stamps::read_prefix`) takes the container's whole stamp: writes under it before it was registered never stamped it, and a reader of an older view would otherwise see a stamp at most `h` over a changed scan. The whole stamp is newer than every write, so such a read is view-only until the next one is shared.
- The hand-keyed caches inside `Timelines` (`Now`: `ways`, `roles`) become memos first (issues/derived-state-recomputed.md).

**Concurrency.** Memo and row tables lock per access, never across a computation: two threads may compute one key, and a keep never replaces an entry that still holds. Entries' `Cell`s become atomics. `Lazy::stale`'s due-key cache (`find_pending`, a function of live stamps alone) is computed under the cutoff's lock by whichever thread asks; the cycle check (a derivation reading its own cutoff's rows) is per thread, and another thread's hold is waited for, not taken as a cycle.

### The store view
- `Backend::view()`: a read-only handle at the last commit. redb gives one (a read transaction keeps the pages it sees until it ends); the memory backend holds its rows in a persistent map. Old rows and blobs stay readable to an open view however the writer deletes them, so the store keeps no reader registry and defers no deletion.
- The pager's committed key tree (root key, top, nodes) is one shared value replaced at each commit; a view holds the one it began on. Decrypted units are cached by (slot, version), shared; a commit drops the versions it superseded, so a shredded version's plaintext goes with the commit, not at the cache's byte bound.
- The memory overlay and the ciphertext store's memory blobs are persistent maps; the ciphertext store gives a view too, taken at publish with the engine's.
- Store reads become a read-only trait (`StoreRead`) that `Transaction` and the view both implement; `Tx`'s read paths take it.

### Publishing and reading
- Every writer step ends by publishing `Arc<View { state, store, blobs, h, seq }>`, under the node lock: after `run`'s store commit, and after a follow or timer that changed `State` or queued events. `osis` keeps the latest under its own short lock (taken only to copy the `Arc`).
- **Event sequence.** Events are numbered by `osis` (`l.seq`, diagnostics and sync events included). Under the node lock `osis` drains the step's events, numbers them, stores the view with `seq` = the last number, then sends them: a callback handling event n reads a view with `seq` at least n.
- The read methods (`get_within`, `get_at_within`, `get_range`, `aspects_within`, `has_content`, `roster`, `role_on`, `readable_by`, `acting_role`, `epochs`, `knows`, `destroyed`, `creation`, `changed`, `header`, `places`, `commit_row`, `version_row`, `listed_at`, `claims_on`, `replaceable`, references, `Engine::memo`'s kept answers) move to a read on a `View`. `Engine` keeps them as reads of a view of its live state, so tests and the sim read through one implementation.
- **Writes inside reads go:** `usable_role` is a pure read; a typed read's `Mismatch`, an `Unreadable` link, `missed_blob` and reader-asked row keys go into a queue the writer drains at its next step; `watch_references` and `listen_commits` are writer calls.
- **Subscriptions and tracked reads register as of their view.** A subscription made from a read (`subscribe`'s `make`, `read_answer`, `read_value`, `track_commits`) registers with `since` = its view's `seq` + 1, without the node lock. The dispatcher notes the last sequence it has taken, under the registry lock: a registration whose `since` is at or below it is sent a `Reread` (it reads again on the latest view and fires if its digest differs), so an event dispatched between the view and the registration is never missed and a render never waits. A follow (`Dispatch::follow`) starts from the digest its view read, so a change no event tells (an `until` passing) between the view and the follow's first settle is told.

### What an open view holds
Each open view keeps alive the map nodes the writer copied since it began (about 1.5 to 4 KB per index key written meanwhile), redb's pages freed meanwhile and its root key. A read call holds its view for the call (`Reader` is crate-private; a stream takes a view per page), and the view `osis` keeps is the latest: an open view pins at most what one read call overlaps.
- A shred commit's old bytes stay readable under the old root key in memory until every read open at that commit ends; spec/crypto.md's Deleted stays deleted then holds once those reads finish (memory is out of scope, notes/local-store.md, Units).

## Risks
- **The view rule** is where a mistake is silent. Debug builds' memo checks (`memo::Checks`) run on views against a fresh run on the same view at the same time; `DecodedCommits`' sampled byte check compares with the view's bytes; a randomized differential compares reads on each published view, with the writer parked at random points of its next transaction (a test hook), with reads on a reopened copy at that commit at the same time.
- **Reader cost during a long transaction**: what the writer touched is view-only until it commits (recomputed once per view, then hit in the slot), and every write empties the row-basis cache, so a reader then walks the rows below each row it takes. Between transactions readers share everything. Count both in the differential's world (rows walked, view-only entries per read) before piece 6.
- **Size**: `Core` has about 200 fields and 139 journaled maps; the move to `State`/`Work` and to `imbl` is broad but mechanical (`imbl`'s `range`, `get` and iteration match `BTreeMap`'s; ordered iteration keeps determinism).
- **Copy cost**: about 40 to 100 KB copied per applied commit at 100,000 entries; counted in bytes, never timed.

## Build plan
Each piece lands alone, with main green. Each named hole gets a memo-level test that fails with its fix undone.
1. **memo, time**: judging time as a per-thread scope; intervals in entries, `Effects` keys and rows; `Effects` due by interval and the node's wake list; `Clock`'s stamps, read-filled `ahead` and `bring_to_now` deleted (the writer steps set their time). Tests: an answer judged before an `until` misses after it with no clock write; a memo hit registers no wake.
2. **memo, views**: one process-wide stamp sequence; the basis (row bases computed through rows, cached per stamp write); the view rule with a thread-local read context (`h`, view id); the per-view slot; prefix registration at the whole stamp; tables `Sync`, per-thread cycle check. Tests: a reader at `h` misses a memo over a row refreshed to an equal answer after `h` (fails with a row's own stamp as its basis); never takes an answer over a write after `h`; hits one whose reads are older; keeps a view-only computation out of the shared table; a fresh prefix read after a write under it is view-only; a reader and a writer in one cutoff on two threads do not panic.
3. **Persistent index state**: `JMap`/`JSet` and flattened `JSetMap`/`JNested` on `imbl`, the held set and `osis_perm::Timeline` too; growing map values restructured; stamps shared by a clone (a deep copy only for `test_copy`); marks are clones; journals and the held undo log deleted. Measure memory per held commit before and after (`tools/memprof`, `memory_per_commit_probe`; coordinator).
4. **`State`/`Work` split**: `Now` caches to memos; writes inside reads queued; stamp-keyed caches under the rule (test: a reader whose record row was rewritten after `h` leaves the writer's decode current).
5. **Store views**: `Backend::view`, the shared committed key tree, version-keyed caches dropping superseded versions, persistent overlay and memory blobs, ciphertext view, `StoreRead`.
6. **Engine views**: publish at every writer step; read methods on `View`; `Engine::read` deleted; the differential of Risks.
7. **osis and kit**: reads on the latest view under its own lock, events numbered before the view is stored, registration as of the view's `seq` with the dispatcher's `Reread`, follows from the view's digest. Tests: a read returns while a write holds the node lock mid-transaction (a test hook parks the writer), failing with reads moved back under the lock; an event dispatched between a tracked read's view and its registration still fires it.

## For Tess
- A shred completes once reads open at it end (What an open view holds): reads last one call. Wording for spec/crypto.md if kept.
- Reads during a sync round show the state before the round until it commits (today they wait and then show the state after).

## Review answered
The adversarial review (commit 2d8c0244fb) found the structure sound and the view rule incomplete. Where each finding went:
1. Memo over a row refreshed to an equal answer (high): the basis runs through rows.
2. The clock (high): time is an input; intervals, not stamped clock keys; wakes are the writer's.
3. Stamp-keyed caches filled from a view (high): the cache rule; the node cache keyed by version.
4. Failure path restores the transaction's own start mark: Rollback.
5. `try_lock` panic in `with_stale` (medium): Concurrency.
6. Tracked reads miss events or wait (high): registration as of the view's `seq`, `Reread`.
7. Whose event count (low): `osis` numbers events before storing the view; every writer step publishes.
8. Two threads computing one key (low): allowed, and a keep never replaces a holding entry.
9. Unit cache keeping shredded plaintext; the ciphertext view (low): The store view.
10. Map values copied whole (medium): map values are small or persistent.
- Writes inside reads not listed: each removed above (`bring_to_now`, `until`, `Cutoff::get_in`'s refresh and `want`, `find_pending`, `DecodedCommits`, pager caches, entry `Cell`s). Found in revision: a prefix first registered by a reader kept an old stamp over a changed scan.
