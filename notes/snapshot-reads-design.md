# Reads from the last committed state: design
> Summary: Proposed design for issues/ui-thread-waits-on-node.md: the engine's index state in persistent maps, so each transaction's end publishes a committed view for the price of a pointer copy; reads run on it with their own store view, never on the node lock; derived values are valid at a view when every read they made still holds with a stamp no newer than the view. Probes, rejected options, build plan.

Status: a design, not built. The probes live on branch `davit-snapshot-reads` (not landed).

## Principle
A read is a function of one committed state, and the writer never changes a committed state: it builds the next one beside it. So a read cannot wait on a write, and reads cost what they cost today.

Words: a **committed view** is the engine's state as one transaction left it (index state, store view, stamp horizon, event count). "Snapshot" is avoided: it is the spec's compaction snapshot.

## Probes
Counted on the branch (its test memory::snapshot_reads_probe in osis-engine's it; a per-thread count of stamped reads and writes by container in `osis_base::memo`), two nodes, 50 and 500 small content commits synced:
- **Reads are index work, not store work.** Each applied commit makes about 337 stamped reads: 19 of the store, 317 of in-memory indexes (131 `ix.commits`, 44 the held set, 12 `pending`, 11 `retention`, about 30 timelines). A value `get` makes 9 (2 store); `role_on` plus `roster` 43 (none store); `readable_by` plus `knows` 15 (none store); a history page of 10 rows 313 (17 store). The same at 50 and at 500 commits.
- **A transaction writes few index keys.** An applied commit: one transaction, one step, about 20 to 25 in-memory index key writes and 11 to 14 store row writes.
- **Persistent maps cost no memory at rest** (standalone, `imbl` 7 against `std`, 32-byte keys and values, counting allocator): `OrdMap` holds 92 to 94 B an entry where `BTreeMap` holds 97 to 101, at 1,000 and 100,000 entries. A map of small sets: `OrdMap<K, OrdSet>` costs 1.4 times `BTreeMap<K, BTreeSet>` at one member a key, 1.3 at four; `OrdMap<K, Arc<BTreeSet>>` costs 1.0 to 1.07. A write with no other version alive copies nothing. A write while another version shares the map copies its path: about 3.9 KB the first write after a fresh clone at 100,000 entries, 1.5 KB a write over a run of 1,000 under one clone (2.8 KB and 0.3 KB at 1,000 entries). `imbl::HashMap` holds 3.3 times `std`, so hash maps become ordered maps.

## Rejected
- **Indexes into the store**, so the store's versioned rows give views for free: every applied commit's 317 index reads would become store B-tree lookups and decodes, beside its 19 today, and the timelines (most of a role read) do not fit rows (a role answer moves by cascade, issues/ui-thread-waits-on-node.md). It would delete the journals, but at that cost to every judgement.
- **A store view alone**: a value read is 7 index reads to 2 store; a role read touches no store. Nothing is gained without the index state.
- **A copy of `Core` per commit**: O(held) per commit (about 30 KB a held commit a node, issues/memory-per-commit.md).
- **A second `Core` following the writer** (replaying its journal): doubles `Core`'s memory.
- **Readers on the live maps plus the in-flight transaction's journal** (the journal holds each changed key's committed value): only the latest view is readable, so a read the writer overtakes must start again (a read that may never finish), and every index access takes a lock.

## Design

### The engine's state
`Core` splits in two:
- **`State`**: every fact a read or judgement reads: `Indexes`, the held set, `held::Timelines` with `osis_perm::Timeline` inside, `sides`, `schemas`, identity and the clock value, `sourced_elsewhere` and the other index-like fields. Every map in it is a persistent ordered map (`imbl::OrdMap`/`OrdSet`; small sets inside a map value as `Arc<BTreeSet>` where cheaper). `State: Clone + Send + Sync`, and a clone costs one pointer copy per field.
- **`Work`**: what only the writer touches: the transaction's scratch (`states`, `pages`, `written`, `listed_before`, the stale lists, `waits`), events, sessions, the compaction trigger, followers' state, test faults.
- Memos and cutoffs are shared by the writer and every view (one table each, behind a lock, not a `RefCell`).

**Rollback is keeping the old value.** `Core::mark` is a clone of `State` and `rollback_to` puts it back; a failed transaction puts back the last published view's `State`. A write under a mark copies its path once (Probes: about 1.5 to 4 KB a key at 100,000 entries, so about 40 to 100 KB an applied commit at 25 key writes): work in proportion to change. Stamps stay outside the maps, so the undoable stamps (`memo::Undoable`) still restore what an undone stretch moved.

**Deleted:** the journals (`engine/journal.rs`'s logs, marks and `Journaled`), the held set's undo log, `CoreMark`'s per-field lengths and most of `rollback_classes` (a field is in `State` or in `Work`), `Engine::read`'s mark and rollback around every read, `Tx::reading`'s load-into-`Core`-then-remove. **Kept:** the per-transaction list of changed keys that the persisted index (`engine/index.rs`) is written from, now a plain set rather than a journal.

### Derived values at a view
Stamps come from one process-wide sequence, so "no newer than the view" means something across containers. A view records the sequence at its publish (its horizon `h`). The rule, for memos, cutoff rows and every other derived value: **a derived value is valid at a view when every read it made holds now and has a stamp no newer than `h`.** It holds now, so nothing changed since it was read; its stamp is no newer than `h`, so that was before the view.
- A reader on a view takes a shared entry only by that rule (an entry also keeps its newest stamp read). The writer reads as today.
- A computation on a view whose reads all hold at stamps no newer than `h` is valid for the live state too, and is kept in the shared table. One that read something the writer has changed since (a stamp newer than `h`) is valid at that view only: it goes into the memo's slot for that view, dropped once a newer view is published, and taints every memo computing over it the same way. During a long transaction, repeated reads on the same view hit that slot rather than recompute.
- Cutoff rows: a reader takes a row by the rule over the row's own derivation's reads, never by "not due now" (a row due at the view and refreshed to an equal answer since would pass that check yet be wrong at the view); otherwise it runs the derivation without keeping it in the row.
- The hand-keyed caches inside `Timelines` (`Now`: `ways`, `roles`) become memos first (issues/derived-state-recomputed.md): a cache dropped by hand cannot tell which view it answers.
- `Effects` and `Feed` are the writer's alone: no view follows.

### The store view
- `Backend::view()`: a read-only handle at the last commit. redb gives one (a read transaction keeps the pages it sees until it ends); the memory backend holds its rows in a persistent map. Old rows and blobs stay readable to an open view however the writer deletes them, so the store keeps no reader registry and defers no deletion by hand.
- The pager's committed key tree (root key, top, nodes) is one shared value replaced at each commit; a view holds the one it began on. Decrypted units are cached by (slot, version): a version never changes, so writer and views share that cache.
- The memory overlay and the ciphertext store's memory blobs are persistent maps; the ciphertext store's backend gives a view like the store's.
- Store reads become a read-only trait (`StoreRead`) that `Transaction` and the view both implement; `Tx`'s read paths (states, pages, ranges, listed parts, references) take it.

### Publishing and reading
- `Engine::run` publishes after the store commit, before it returns: `Arc<View { state, store, memos, h, events }>`. So a read after a write returns sees it. `osis` keeps the latest under its own short lock (taken only to copy the `Arc`); the node lock covers writes, follows and the event queue.
- The read methods (`get_within`, `get_at_within`, `get_range`, `aspects_within`, `has_content`, `roster`, `role_on`, `readable_by`, `acting_role`, `epochs`, `knows`, `destroyed`, `creation`, `changed`, `header`, `places`, `commit_row`, `version_row`, `listed_at`, `claims_on`, `replaceable`, references) move to `View`. `Engine` keeps them as calls on a view of its live state, so tests and the sim read through the one implementation.
- A view lives for one read call; a stream takes a new view per page, as it resumes by key today.
- **Writes inside reads go:** `usable_role` is a pure read (it only reads `awaits_setting`); a typed read's `Mismatch`, an `Unreadable` link and `missed_blob` go into a queue the writer drains at its next transaction; `watch_references` and `listen_commits` are writer calls, not reads.
- **Event order:** a view carries the count of events published with it, and `Pump::step` drops a listener's events up to the count of the view its value was read on, as `read_with` does under the lock today.

### What an open view holds
Each open view keeps alive the map nodes the writer copied since it began (about 1.5 to 4 KB per index key written meanwhile), redb's pages freed meanwhile, and its root key. Views last one read call, so this is bounded by the writes committed during one read.
- A shred commit's old bytes stay readable under the old root key in memory until every view open at that commit ends. spec/crypto.md's Deleted stays deleted holds once the reads open at the deletion have finished; memory is already out of scope (notes/local-store.md, Units).

## Risks
- **The derived-value rule** is where a mistake would be silent (a stale answer at a view). Debug builds' memo checks (`memo::Checks`) also run on views, against a fresh run on the same view, and a randomized differential compares reads on each published view with reads on a reopened copy at that commit.
- **Reader cost during a long transaction**: what the writer touched misses for every read on the view until the transaction commits; the per-view slot stops it repeating per read.
- **Size**: `Core` has about 200 fields and 139 journaled maps; the move to `State`/`Work` and to `imbl` is broad but mechanical (6 uses of `btree_map`/`btree_set` types outside tests in engine and perm; `imbl`'s `range`, `get` and iteration match `BTreeMap`'s).
- **Copy cost**: about 40 to 100 KB copied per applied commit at 100,000 entries (Probes); it is in proportion to change. Counted in bytes, never timed.

## Build plan
Each piece lands alone, with main green.
1. **memo**: one process-wide stamp sequence; the view rule (a thread-local horizon a view read sets), an entry's newest stamp, the per-view slot; memo and cutoff tables `Sync`. Tests at the memo level: a reader at `h` never takes an answer computed over a write after `h`, and hits one whose reads are older. No behaviour change for the writer.
2. **Persistent index state**: `JMap`/`JSet`/`JSetMap`/`JNested`, the held set and `osis_perm::Timeline` on `imbl`; stamps shared by a clone (a deep copy only for `test_copy`); marks are clones; journals and the held undo log deleted. Measure memory per held commit before and after (`tools/memprof`, `memory_per_commit_probe`; coordinator).
3. **`State`/`Work` split**: `Now` caches to memos; writes inside reads removed (`usable_role`, diagnostics and missed blobs queued).
4. **Store views**: `Backend::view`, the shared committed key tree, version-keyed unit cache, persistent overlay and memory blobs, `StoreRead`; `Tx` reads over it.
5. **Engine views**: publish at `run`'s end; read methods on `View`; `Engine::read` deleted. The differential of Risks.
6. **osis and kit**: `Reader` on a view, the latest view under its own lock, `Pump` by the view's event count. Test: a read returns while a write holds the node lock mid-transaction (a test hook parks the writer), failing with reads moved back under the lock.

## For Tess
- A shred completes once reads open at it end (What an open view holds): reads last one call, so it is short. Wording for spec/crypto.md if kept.
- Reads during a sync round show the state before the round until it commits (today they wait and then show the state after).
