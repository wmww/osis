# Resource budget: every holding has a payer
> Summary: Proposal answering issues/resource-limits.md, not built: one node-wide budget per resource (memory, storage), set by node configuration; every sheddable holding charged to one payer (a unit, a source, a cache) in a fixed tree of classes with equal weights; past the room, the payer furthest over its fair share gives way (stop taking, else drop), told as today's refusals and closes, re-judged when its share grows. Places probed, what it removes (about 12 per-place caps become derived) and adds, build order, questions for Tess.

## The principle
**Every byte a node holds for something other than what it promises to hold is charged to one payer, and a payer gives way only while it holds more than its fair share.** Fair share is max-min (water-filling) over a fixed tree of classes with equal weights at each level, so the only picked number is the configured total per resource; every per-place cap becomes a payer's share at that moment. A hostile party's use is bounded by the shares of the payers it controls, in the classes it can reach; honest use at or below its share is never shed.

This is not new machinery so much as one rule the code already applies in four places, each with its own number: kept units give way "the one using most" under `total_bytes`; `IN_BOUND` closes "the connection holding the most"; `OUT_BOUND` gives each connection "the bound over the connections up", with one reply past share for a connection holding nothing and a close after half the stall time; the peer budget charges every unstamped entry to its source (spec/sync-store.md §5). The design makes these one service with one rule, and charges what no rule counts today.

## What is held today (probed)
Each checked in code; "per X" means bounded per X and growing with the number of X.
| Place | Holds | Bound today | Payer |
|---|---|---|---|
| transport `link`/`quic` | QUIC windows 1 MiB + 16 × 64 KiB reads each way (`CONN_MEMORY`, about 2 MiB), a reader task and channels | per connection | the connection's source |
| `link::serve_conn` before any session | quinn state, a task, until `LINGER`/idle; the node never sees it | `MAX_INCOMING` handshakes per listener only | a stranger connection |
| `session` | partial frame, unanswered requests, held requests, request maps, clock samples | `IN_BOUND`/`OUT_BOUND` node-wide for frames only, 256 MiB each | source |
| `opens::Conn` | `peer_gen` (a filter arriving, up to 2^22 entries, about 10 MB coded), `shown`, `tested_ix`, listing pages, `heard` | per connection; records with a member also kept in memory between connections (`RECORD_BUDGET` doc) | source |
| `streams::pull::Pulling` | `pending` (≤ `REPORT_WINDOW` messages of ≤ `MAX_MESSAGE`), `queue`, `failed`, `settled`, `taken`, `listing`, `join_listing`, `reporting` | per connection; listings grow with what the peer lists | source |
| `Known` rows | presence, heads, refusals: a record's durably in its rows, a connection's and ephemeral ones in the store's memory part | a record's under `RECORD_BUDGET`; a connection's none | source (storage for record rows, memory for the rest) |
| `deposits::Offers` | per connection and key | per connection × units | source |
| peer budget (`over_peer_budget`) | unstamped entries giving nothing held, durable and ephemeral summed into one number | `peer_bytes` 64 MiB per source; sources unbounded in count (charges are not in `RECORD_BUDGET`, which counts row bytes) | source, split by resource |
| records (`osis-store` record) | rows of every module; a record in use is never evicted | `RECORD_BUDGET` 256 MiB, LRU | record (a source), storage |
| engine `waits::Loose` | loose records, in memory | only through their carriers' charges | the carrier entry's payer |
| engine `apply/walks.rs` | each waiting slot's frontier, O(blobs it lacks) | per waiting commit | the waiting entry's payer |
| kept units | entries, tombstones, ephemeral entries | `entries`, `bytes`, `total_bytes`, `memory_bytes`, `memory_total` (`store::Policy`) | unit |
| deposits | per unit, ephemeral ones in memory | deposit budget per unit (spec'd minimum) | unit |
| `memo::Memo` | current answers plus up to `SWEEP` times as many stale | grows with state held | current: fixed; stale: a cache |
| pager | unit cache, node cache, transaction spill | `unit_cache_bytes` 16 MiB, `node_cache` 4096, `spill_bytes` 16 MiB | caches |

Two findings beyond the issue: the peer budget adds memory and storage into one number (they are different resources), and `RECORD_BUDGET` lets a few dozen peers proving fresh things evict every honest record (spec/sync-hostile.md §2), because a record that shares nothing competes with one that shares everything.

## Fixed and sheddable
- **Fixed**: what the node promises to hold: entries of units it reads and what the engine derives from them (current memo answers, decoded state), its own writes, role entries (taken outside caps, spec/sync-store.md §6), and the per-connection minimum the protocol needs to progress (one frame each way, as `OUT_BOUND`'s one-past-share). Counted, never shed. Fixed beyond the total is reported (status: over budget) and everything sheddable goes to its floor; no promise is broken to fit.
- **Sheddable**: everything else, each under one payer. A holding derived from another (a walk's frontier, a loose record, a `Known` row, a reply allowance) is charged to that holding's payer and moves with it (as charges move today at `gone`/`heir`).

## Payers and classes
The same tree for each resource, over the room (total less fixed):
- **Units**: payer per unit. Entries of units kept unread, every unit's ephemeral entries, deposits. A writer of S (stamped entries) or a depositor competes only within S's share; per-thing `things` caps stay as the user's explicit limit on a payer.
- **Sources**: payer per source (`store::Source`: a record, or a connection with none), the project's existing unit of peer accounting. Connections of one record share its payer (two connections to one peer use one record, spec/sync-opens.md §3).
  - **Standing**: a source with an open by a credential the public does not hold, or a connection this node dialed.
  - **Strangers**: every other source: connections before an open stands, peers sharing nothing, records holding no open, transport connections that never opened a session (the transport charges them).
- **Caches**: payer per cache (pager caches, spill, stale memo answers). Shed silently; recomputed.

Why sources, not units or connections, for peer state: what a peer's word makes the node hold is the peer's, wherever it lands (spec/sync-hostile.md principle); a connection is free to make, so charging per connection gives a flood a share each, while a stranger flood confined to its class harms only strangers. Per-unit splitting of a source's state is possible (most of it is per (source, S)) but adds a second axis for little: a source's charges within a unit already count against that unit only where they are entries.

What a hostile party gets: with no credential, at most the strangers' share, shared with other strangers: it can delay new inbound connections' first steps, never an established sharing, a dial of this node's or a unit's data. With a credential, one source's share per record it holds; a party able to mint node things holding a path to its role multiplies that (question 1).

## The rule
- **Ask**: a holder about to hold more of a sheddable kind asks the budget for its payer. Granted if it fits the room, or if the payer stays within its fair share (then a payer over its share gives way to make the room).
- **Give way**: past the room, the payer furthest over its fair share gives way, top down through the tree. Two ways, cheapest first:
  - **Stop taking**: whatever the node pulls or flow-controls waits: no more reads from that connection (the session's held request, as `OUT_BOUND` today), a smaller QUIC receive window (quinn 0.11 `Connection::set_receive_window`, checked), no further Fetch or Pull for that source, no filter page read. A payer holding nothing may take one minimum step past its share, in turn, so every payer progresses.
  - **Drop**: holdings already taken: a source's charged entries refused for room (as the peer budget does now), a connection closed (as `IN_BOUND` does), a record evicted (a first contact), a unit's entries give way (as `total_bytes` does), a cache emptied. A payer that waited half the stall time on stop-taking drops (the `OUT_BOUND` rule), so a stalled payer never holds room for good.
- **Told** by what exists: code 12 and `full` for entries (spec/sync-streams.md §4 Full), a close for a connection, a missed Resume for a record. No new message.
- **Fair share** is computed by water-filling at each level of the tree, payers kept ordered by holding: an ask or release costs O(log payers); a give-way names its payer in O(depth × log payers).

## Convergence: a shed is a standing verdict
A give-way is a refusal "no room for payer p", judged against p's share; it stands only while that share stands (notes/convergence-design.md, the principle). Today's Full mark already has this shape: it keeps the least room an entry it refused needs and is owed once "a cap that refused has that room". Under the budget the cap is the payer's share: a source's mark is owed once its share has that room, and the source is pulled again from the start. So nothing a source showed is lost silently: entries come back by the mark, a closed connection's peer reconnects and is read from its record, an evicted record is a first contact, a cache recomputes. The rows-per-shown-entry budget of convergence piece 2 is the same thing: rows are a source's storage charge, past its share a mark.

Churn: a share moving up and down by little could pull a source from the start at each move. The mark is owed once the share has the room of the entry refused, as today; if relisting churn shows up in a count test, owing it at twice the charge it was refused at is a performance switch (notes/arbitrary-values.md), like `SWEEP`.

## Memory and storage
Two resources, two totals, one tree shape and one rule. Each holding is counted in the resource it uses: a record's rows in storage, its in-memory copy while it has a member in memory; durable charged entries in storage, ephemeral ones in memory (splitting `peer_bytes`). Disk is cheaper but not free: a source's durable charges and records are unbounded in count today.

Counting: each holder counts its holdings at a cost estimate, as `entries::overhead` and `MEM_ROW_COST` do. A counting global allocator gives the true heap total; the node-wide view (the status the issue asks for) shows the total, fixed, each class, the largest payers and the uncounted gap. A count test at n and 10n (connections, units, entries, listings) asserts the gap does not grow with n: it finds any holding nobody charges, the class of bug this issue is.

## Where it lives
One service, `osis_base::budget` (osis-base is below transport, store, engine and sync), one per node, handed to each subsystem; not a static partition, because shares must follow demand (an idle class's room goes to a busy one) and a static split would need picked fractions. Payers are registered by the subsystem owning their lifetime (transport for stranger connections before a session, opens for sources, store for units, each cache itself) with a give-way callback; the budget never reaches into a subsystem's state.

## Configuration and defaults
Node configuration data sets the totals: `memory` and `storage` in `caps^.0`'s `policy` (spec/sync-set.md §1), local policy. Every other bound derives: shares by the rule, the number of connections served at once as the room over the per-connection minimum. Default totals are facts, not picks: the memory the machine (or its cgroup) gives the process and the free space of the store's volume at start (question 2).

## What it removes and adds
Removed or derived: `IN_BOUND`, `OUT_BOUND` (the rule they state becomes the general one), `RECORD_BUDGET` and its LRU order, `Policy::peer_bytes`, `entries`, `bytes`, `total_bytes`, `memory_bytes`, `memory_total` (per-unit and total caps become unit shares; an entry's overhead is in its bytes, so the count cap goes), `unit_cache_bytes`, `node_cache`, `spill_bytes`, `MAX_INCOMING`, fixed QUIC windows (`STREAM_WINDOW`/`CONN_WINDOW` become the initial window, grown within share). Spec: sync-transport §5 Served connections, sync-store §5 Peer budget and Caps, sync-opens §3 record budget, sync-streams §4 Full's "cap that refused", sync-hostile §1-§2 memory clauses; their notes/arbitrary-values-table.md rows. The issue's "Sync memory the caps do not count" closes: the removal event and parked follow entries are charged like any holding.

Kept: `MAX_*` wire and decode bounds (input validation), `REPORT_WINDOW` and the unanswered windows (protocol constants peers rely on; their memory is the source's), the deposit budget's spec'd minimum (a promise to depositors: a floor on the unit's share for deposits), per-thing `things` caps.

Added: the budget service and its tree; a payer handle in transport, opens, streams, store, engine waits and the caches; the counting allocator and status view; the two config fields; the share-based Full mark.

## Build plan
Each lands alone; later pieces depend on 1.
1. **Service and view**: `osis_base::budget` (payers, tree, water-filling, ask/release, give-way callbacks), counting allocator, status view, config fields. Unit tests on the rule alone (fair share, give-way order, one-past-share progress).
2. **Sources' memory**: transport stranger connections and windows, session (`IN_BOUND`/`OUT_BOUND` go), opens, streams, deposits offers, charged to their source; standing/strangers classes. Count test of the gap at n and 10n connections.
3. **Peer budget split and records**: `peer_bytes` and `RECORD_BUDGET` become source shares per resource; Full mark owed by share; records classed by standing.
4. **Units**: store `Policy` caps become unit shares; deposits; engine waits and loose records charged to their entry's payer.
5. **Caches**: pager caches, spill, stale memo answers.
6. Spec and model: the rule is small enough to state in spec/sync-hostile.md §1 as a property and a few lines in sync-transport §5; a TLA or Python model of the tree checking that a payer at or below share is never shed and every shed source is re-pulled once its share has room, written before piece 2 lands.

## Questions for Tess
1. **Sybil sources with standing.** Payer per record lets a party able to mint node things holding a path to a role (a hostile account adding nodes) take a share per node thing. Grouping standing sources by sharing point instead confines a hostile holder to peers sharing that point, at the cost of splitting each connection's state across its opens. Proposed: per record now; per sharing point if it proves needed.
2. **Default totals.** The machine's memory and free disk (shed only when the machine is out) versus requiring the operator to set them. Proposed: machine facts as defaults, set totals override.
3. **Equal weights.** Siblings get equal weight when all contend: units, sources and caches a third of the room each, strangers half of the sources' third. Any unequal weight is a picked number; equal is the only free one, but the tree's shape is still a choice (strangers as a top-level sibling would get a quarter). Accept this shape?
4. **Fixed over budget.** A node whose promised holdings exceed its total keeps them and sheds all else, syncing at the per-connection minimum. The alternative, refusing new reads, removes something a user can do: proposed not to.
