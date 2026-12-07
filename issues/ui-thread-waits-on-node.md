# The UI thread waits on a busy node
> Summary: kit renders on the UI thread and every osis read there takes the node lock, so a re-render waits for whatever holds it (a sync apply, a commit): the app freezes while sync works. The target is reads from the last committed state; its design stops on the engine's derived values, which assume one live mutable state, so building it is a redesign of `Core` and the memo layer, not a direct job (Design, below).
> Priority: normal
> Tags: kit, app, osis, engine

- Where it waits: kit render reads (`Data` reads through `Osis`), `settle` running a session's merge (it commits pending typing and reads the merged text), `TextSession::edit` saving inline after a pause when no runtime arms the idle timer.
- Not waiting: `splice`/`text` during a save in flight (test `text::text_keystroke_does_not_wait_for_a_save`).

## Design: reads from the last committed state
Goal: a read answers from the state as of the last committed transaction, so it cannot wait on a write by construction; no public API change. Cause checked by reading the code (no run needed: the wait is the one `Inner::eng` mutex).

### What a read needs exclusive access for today
Every osis read goes through `Reader { e: &mut Engine }` under `Inner::eng`. Under it:
1. **The store.** `Store::transaction` takes `&mut Store`: the pager's decrypted node and unit caches, its stamps (`Stamping`) and the memory overlay are mutated by reads. `Engine::read` opens a full store transaction for every value read.
2. **Core's state caches.** `Tx::reading` (`engine/tx.rs`) loads the state into `Core::states` and `Core::pages`, then removes what it loaded. The cache is used only as scratch: a read already decodes from the store each time. `Engine::read` takes `Core::mark` before and `rollback_to` after.
3. **Every in-memory index a judgement reads.** These are `Core`'s journaled maps (`Indexes`: commits by ID, `by_aspect`, `by_thing`), the held set and `held::Timelines` (roster, `keys_open`, `role_now`, `acting_role`), `sourced_elsewhere`, `dedup`, `key_salt`, link keys and epochs (large values).
4. **Derived values filled by reads.** `Memo`, `Cutoff` (a `RefCell`) and `held::Now`/`ways` caches are filled inside `&self` reads, and their hits are checked against the containers' current stamps (`memo::Stamps`).
5. **Writes made inside reads.** `Reader::role_on` calls `Engine::usable_role`, which is `Engine::run`, a full write transaction. A typed read that fails to decode reports a diagnostic (`Engine::report`, into `Core::events`). Watches change follows (`watch_references`, `listen_commits`).
6. **Event order.** `Pump::step` reads a listener's value under the lock and drains the queue inside it (`read_with`), so it knows which events the value already shows.

### How each becomes readable from a committed snapshot
- **Store (1):** possible. Rows are versioned. The commit deletes superseded rows (`Journal::old_rows`, `pager.rs`). A snapshot handle pinned to a committed version needs a registry of open snapshots, and the deletion of rows superseded since the oldest open snapshot deferred until it closes. While a read is open its old root key stays in memory, which local-store.md puts out of scope. Each snapshot needs its own cache, or a shared cache keyed by version. The overlay and the ciphertext store (large values) need the same.
- **State scratch (2):** direct. The snapshot gets its own scratch `states`/`pages`, dropped after the read, as today.
- **Writes in reads (5), event order (6):** direct. `usable_role` becomes a pure read. Diagnostics go to a channel. Follows stay writer-side. Each snapshot carries the event sequence it is as of, so `Pump` drops events up to it.
- **Indexes (3) and derived values (4): the snag.** Three ways, none direct:
  - *Copy `Core` per commit:* costs O(held) per commit, against notes/principles.md. Measured, live heap is about 30 KB per held commit per node, linear in commits held (issues/memory-per-commit.md: `tools/memprof` over `memory::memory_per_commit_probe`, 50 and 500 commits). That rules it out.
  - *Persistent (structurally shared) containers for every `Core` field a read reaches:* publishing a snapshot is then O(1), and a write copies O(change × log n) nodes. That fits the principle, and rollback becomes "keep the old root" (the journals go). But the read surface reaches most of `Core` (item 3 plus everything `keys_open`, `epochs` and large reads derive from). Stamps and memos also have to work per version: a snapshot reader cannot trust a hit checked against stamps the writer has moved since. So either memo tables are keyed by version (a reader on an old snapshot recomputes), or reads skip memos (each role read walks the timeline: cost per read grows with role history). That is a redesign of the derived-values layer (notes/engine.md, Derived values), the hardest-tested part of the engine. Not measured: the memory factor of persistent maps over `BTreeMap`/`HashMap` on `Core`'s ~30 KB per commit. Measure it before choosing this.
  - *Reads that need no `Core`:* every fact a public read uses lives in the store, written by the writer in its own transaction (much of it already does: state rows, commit records, the persisted `node/*` index, reference rows), and the `Reader` runs on a store snapshot alone. Open question: role reads. `keys_open(thing, t)` for any thing walks the grant timelines. A stored answer per (thing, holder) moves by cascade (a folder's grant change moves every descendant), so it is not O(change) per commit. Walking stored grant rows per read costs O(role history reached) per read, with no memo.

### What the lock would still cover
Writes (local commits, sync steps, undo), follows and the event queue. Reads take it at most for an instant, to fetch the latest snapshot handle.

### Why this stops here
Store snapshots and the read-path cleanups (items 1, 2, 5, 6) are direct. Without the indexes and derived values (3, 4) they give nothing: a read still takes the engine to judge roles and find commits. Both ways to make those readable are an engine-wide redesign with an open cost question, not a build from this design. Next: measure both ways before picking (a coordinator call; it meets issues/memory-per-commit.md and slim-design H, which also reshape what `Core` keeps per commit) (persistent `Core` with per-version memos, or `Core`-free reads with a stored or walked role answer). Or accept for now the interim of sync releasing the lock between settle rounds: shorter waits, not none.
