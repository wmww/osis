# Resource limits: one node-wide budget system
> Summary: osis has no coherent memory budget: memory is bounded per connection and per input, never node-wide, so spec/sync.md §2 Bounded input ("no peer input causes unbounded allocation") is not met for memory. Wanted: node configuration data sets budgets, one node-wide view of memory and storage and what each subsystem uses, subsystems ask the budget and shed by a fair rule. Lists every place with no real total limit today. Design: notes/resource-budget-design.md (proposal, not built).
> Priority: low
> Tags: security, sync, engine, tess-call

No arbitrary per-subsystem memory caps: a cap picked per place is no more correct than none. Storage caps and per-thing budgets stay until the system exists; `MAX_*` wire and decode bounds are input validation and stay.

## The system wanted
Proposed in notes/resource-budget-design.md (one payer per holding at its places in one graph, final before recoverable, max-min kept shares, slots and fair queueing of slot time, resumable per-connection work, model core/test/budget-model, build order, questions for Tess). The note's table is the probed list of holdings; it also finds storage unbounded across sources (peer charges are not in `RECORD_BUDGET`) and `RECORD_BUDGET` evictable by peers sharing nothing (issues/stranger-records-evict-honest.md).

- Node configuration data (a node-local setting, like `caps^.0`) sets the budgets: how much memory and storage the node may use.
- One node-wide view: what the system has, what each subsystem holds now (sessions, transport, opens, streams, deposits, engine waits, memos, the store's memory part).
- A subsystem about to hold more asks the budget; past it, the node sheds by one fair rule (which connection, source or entry goes, how it is told), the same everywhere.
- Must pass notes/arbitrary-values.md: the defaults derive from the configured total, not picked per place.

## Where nothing bounds the total today
Each is bounded per connection, per input or per thing at most; the total grows with what is listed.
- **Open connections and their transport buffers** (osis-transport `link`, `quic`): up to `link::CONN_MEMORY` (about 2 MiB each way) per connection, a reader task and channel each; a node serves any number (spec/sync-transport.md §5). Grows with connections.
- **Transport connections that never open a session** (`link::serve`/`serve_conn`): each keeps quinn's connection state, a task and a channel until its first stream or `LINGER` idle; the node never sees them (`Input::Up` comes with a session). `MAX_INCOMING` bounds handshakes in progress per listener, not connections past them. Grows with connections opened.
- **Sessions** (osis-sync `session`): per connection one partial frame and `UNANSWERED`; node-wide only `IN_BOUND` (received frames) and `OUT_BOUND` (unwritten plus reply allowances). Per-session state beyond those (request maps, clock samples, proofs) grows with connections.
- **Peer filters** (osis-sync `opens`): per connection the generation arriving (`peer_gen`) and the held entries of its record, up to 2^22 entries and as many additions (about 10 MB coded, more decoded). Records are bounded by `RECORD_BUDGET`; connections without a record are not. Grows with connections.
- **Messages held while bodies arrive** (osis-sync `streams::pull`, `Pulling::pending`): up to `REPORT_WINDOW` messages per connection, each up to `MAX_MESSAGE`. Grows with connections.
- **Streams' per-source state** (`Known` rows: a record's durable, a connection's in the store's memory part; `Pulling` sets: `queue`, `failed`, `settled`, `join_listing`, `listing`): presence, heads and refusals per (connection source, S), what a listing under way has listed so far. Grows with connections times shared set, and with what a peer lists.
- **Deposits and opens per-connection maps** (`deposits::offers` conns and loose, `stranded` out): grow with connections times units.
- **Loose records** (`waits::Loose`): every loose record in RAM, bounded only by the carriers' peer budgets, per connection for record-less peers: issues/sync-unbuilt.md.
- **Peer budget for record-less peers** (spec/sync-store.md §5 Peer budget): charged per connection, so the total grows with connections.
- **Blob waits** (osis-engine `apply/walks.rs`): a waiting commit's walk keeps only its frontier (per lacked blob, notes/decode-bounds.md), but waiting commits are not bounded in total.
- **Memos and caches** (osis-base `memo::Memo`, perm memos): at most twice what is current plus what was asked since (`SWEEP`), so they grow with the state held; no node-wide budget. The store pager's unit cache is bounded (`unit_cache_bytes`).
- **Deposits**: one deposit budget per unit (spec/sync-deposits.md §1), no node-wide total; ephemeral deposits are held in memory and grow with units held.
- **The store's memory part** and per-entry module memory beyond it: below, Sync memory the caps do not count.
- **Decode and write paths** that load a whole state: issues/paged-state-loaded-whole.md; ephemeral decode ratio: issues/eph-node-cost-bounds.md.

## Sync memory the caps do not count
osis-sync's memory caps count what an ephemeral entry and tombstone hold in the store's memory part (notes/sync-store.md Caps and policy, `entries::overhead`), not the node's memory per entry:
- An entry removed untombed (give-way, its source gone) leaves its memory log removal event (`memory::REMOVAL`, about 0.4 KB) for `MAX_DRIFT`, charged to nothing: a peer cycling entries through give-way keeps up to its rate times `MAX_DRIFT` of events past the cap. Charging the event to S until the sweep (or serving no removal event for an untombed removal) would close it.
- Per ephemeral entry, streams keeps presence and refusals in `Known` per source, and follow keeps a parked entry per awaited value: neither counts toward the memory caps.
- The memory log is plain maps (`store::memory`): moving it into the memory store as rows (so `Store::memory_held` sees it whole) made a test count reads the maps hide: `Streams::ephemeral` reads each listed member's log at a join (one read per member at an idle reconnect, `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n`). The work is there with the maps too; listing only the members `memory_since(min mark)` names would end it.

- `keys.0` `steps` entries per epoch are unbounded: a reader with may-grant can add claim-check cost (issues/junk-freeze-costs-a-rotation.md).
