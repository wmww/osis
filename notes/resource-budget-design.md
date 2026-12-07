# Resource budget: every holding has a payer
> Summary: Proposal answering issues/resource-limits.md, not built, revised for its second review: one node-wide budget per resource (memory, storage) set by node configuration; every sheddable holding charged to one payer at the places where the node holds it (every held strong of the closure, pooled; sources by holder path, a may-grant grantee under its granter; strangers, client sessions, dials; caches on free room only), equal weights; final holdings (a store's only copies) before recoverable ones; kept holdings shared max-min over the room less one per-connection minimum; turns by fair queueing of slot time, owned slots per place, shared slots held at most the stall time; marks owed by share or by an input move (one rule with notes/convergence-design.md); resumable work; a returning dialer placed at its handshake. Places probed, the rule, protocol changes, the model (core/test/budget-model) and its controls, removals, build order, questions for Tess, answered findings.

## The principle
**Every byte a node holds for something other than what it promises to hold is charged to one payer, at the places where the node holds it, and a payer gives way only to one further under its fair share.** Fair share is max-min over one graph of places with equal weights: the node's room flows from the root and splits equally, at every place, among the children that still want. So the only picked numbers are the configured totals, and every per-place cap becomes a payer's share at that moment. A party's use is bounded by the shares of the places it can make the node hold something; what it mints inside one place splits that place's share, never another's.

The code already applies this rule in four places, each with its own number: kept units give way "the one using most" under `total_bytes`; `IN_BOUND` closes "the connection holding the most"; `OUT_BOUND` gives each connection its share with one reply past share for a connection holding nothing; the peer budget charges every unstamped entry to its source (spec/sync-store.md §5). The design makes them one service with one rule and charges what no rule counts today.

## What is held today (probed)
"Per X": bounded per X, growing with the number of X.
| Place | Holds | Bound today | Kind under the design |
|---|---|---|---|
| transport `link`/`quic` | QUIC windows (`CONN_MEMORY`, about 2 MiB), a reader task, channels | per connection | floor F (state) and step S (credit) |
| `link::serve_conn` before a session | quinn state, a task, until `LINGER`/idle | `MAX_INCOMING` handshakes per listener | floor, strangers |
| `session` | a partial frame, unanswered and held requests, request maps, clock samples | `IN_BOUND`/`OUT_BOUND` node-wide, 256 MiB each | step |
| `opens::Conn` | `peer_gen` (a filter arriving: a `Run` of up to 2^22 entries, about 10 MB), `shown`, `tested_ix`, `heard` | per connection | to storage (the record's filter), tested per page |
| `streams::pull::Pulling` | `pending` (≤ `REPORT_WINDOW` = 64 messages of ≤ `MAX_MESSAGE` = 9 MiB), `queue`, `failed`, `listing`/`join_listing` (a `BTreeSet` of every blob listed so far) | per connection; listings grow with S | one message in hand per step; listing to storage, resumable |
| `Known` rows | presence, heads, refusals | a record's under `RECORD_BUDGET`; a connection's none | recoverable, the source's |
| `deposits::Offers` | per connection and key | per connection × units | recoverable, the source's |
| peer budget (`over_peer_budget`) | unstamped entries giving nothing held, durable and ephemeral in one number | `peer_bytes` 64 MiB per source, sources unbounded | recoverable, split by resource |
| records (`osis-store` record) | rows of every module | `RECORD_BUDGET` 256 MiB, LRU | recoverable, the record's places |
| engine `waits::Loose`, `apply/walks.rs` frontiers | loose records, a waiting slot's frontier | through their carriers | the carrier entry's payer |
| kept units, deposits | entries, tombstones, ephemeral entries, deposits | `store::Policy` caps, deposit budget | final, the unit's place |
| `memo::Memo`, pager | stale answers, unit cache, node cache, spill | `SWEEP`, `unit_cache_bytes`, `node_cache`, `spill_bytes` | caches |
| `driver::dials` discovered | LAN-discovered addresses | `DISCOVERED_KEEP` 1024 | recoverable, the discovered class |

## Fixed, final, recoverable, caches
What a node holds falls in four tiers by what losing it costs; a tier gives way only once the tiers below it hold nothing it could take.
- **Fixed**: what the node promises to hold: entries of units it reads and what the engine derives from them (current memo answers, decoded state), its own writes, role entries (spec/sync-store.md §6). Counted, never shed. Fixed beyond the total is reported (status: over budget); everything else goes to its floor and sync runs in turns; no promise is broken to fit. A writer of a thing the node reads can always make it read more (strongs to new things granting it read), so the hostile bound is "the shares of the places a party reaches, unless it writes what the node reads".
- **Final**: what a node holds for others that nothing gives back once dropped: a kept unit's stamped entries, deposits and ephemeral entries. A store's copy may be the last one (its writers offline), so dropping it may lose data for good. Shared max-min over the room less fixed less M.
- **Recoverable**: what comes back by a step: records and their rows, marks, filters, presence, charged entries giving nothing, memory copies of what storage holds. A dropped record is a first contact, a row comes back by a listing, a memory copy reloads. Shared max-min over the room less fixed, final and M. A final ask may make a recoverable item give way whatever its share (the one furthest over its share first); a recoverable ask never takes a final item.
- **Caches** (pager caches, spill, stale memo answers): free room only. A cache has no share and gives way to any ask, so it never crowds anything and needs no number.

Nothing per connection is fixed: a connection's floor and step are its payer's. A holding derived from another (a frontier, a loose record, a `Known` row) is charged to that holding's payer and moves with it, as charges move today at `gone`/`heir`.

## Places: where the node holds it
One graph, the same for each resource; every leaf is a payer, every inner vertex a place.
- **Closure**: the node closure from the node root, by **every held strong** (`Closure::out`/`inn`), not the spanning tree: a thing reached by several strongs is a child of each referrer and draws on each (Shares). Each thing T has as children, beside the things it holds:
  - **T's unit**, split into stamped, deposits and ephemeral (so depositors never crowd stamped entries; the deposit budget's spec'd minimum is a floor on the deposits child). While a fight is held at a store (notes/forks-principle.md, The store), the stamped child splits by side, an entry both sides take a child of both: one side's flood crowds only its own side's part.
  - **T's sources**, where T is a sharing point: grouped by the proof's holder path into T, hop by hop (T's roster holder, that holder's holder, down to the proven node thing; spec/sync-opens.md §2 claimed paths), then the record. A roster holder added by a may-grant grant sits under the group of the holder whose path the grant write states (signed, fixed in the write), so a may-grant holder's grantees split its own group. An open with no proven path to T goes to T's unproven group. A record with opens at several sharing points is a child of each.
  - **T's dials**: a connection this node dialed to a `dial.0` entry of T, before any open stands.
- **Strangers**: every source with no place yet: first contacts, records holding no open, transport connections that never start a session (the transport charges them). Per source.
- **Client sessions**: the main session and each client thing (spec/sync-transport.md §6); they prove nothing and open nothing.
- **Dials elsewhere**: configured addresses, LAN discovery: a class each, until an open stands.

A source moves when its standing does: a returning dialer goes to its record's places at its handshake (Protocol changes), an open standing adds the connection under the sharing point, the last open ending moves it to strangers. Nothing moves a thing: its places are its referrers, a function of the held strongs, so two nodes with one closure place alike.

**Who can mint what.** A payer is cheap to make only below some place, and lands there:
| Party | Mints | Lands |
|---|---|---|
| anyone | connections, fresh node things, records sharing nothing | strangers |
| an account holder | node things on its account | under each sharing point, the account's holder group |
| a redeemer of a published link | joiners on K (spec/links.md §2: L grants each joiner on K) | under the target, K's group |
| a may-grant holder H on T | holders on T | under T's sources, H's group |
| an admin of a holder H | holders below H | below H's group |
| an admin of T | holders on T at the top of T's sources | trust: an admin may crowd T's sources |
| a writer of T | things, sharing points and kept units (strongs from T) | T's children, and extra referrers of things others hold |
| a dial list writer | `dial.0` entries | T's dials, T the thing listing them |

So equal weights give a group of a thousand peers what a group of one gets: any other weight is a picked number.

## Shares
**Progressive filling**: the room flows from the root; each vertex splits what reaches it equally among its children that still want; a payer stops drawing at its demand and its flow goes back to its siblings. In a tree this is hierarchical max-min. A vertex with several parents draws on each (pooled), and a cycle of strongs returns flow it does not absorb, so the shares are the fixed point of the split. Properties:
- **A strong takes only from its writer's place.** A strong from X to Y gives Y a part of X's flow; X's other children lose that part; nothing outside X loses. So a writer referencing the user's things gives them flow and never captures them: their honest referrers still give what they gave (the model's P2 is measured against the graph without the adversary's strongs into honest things).
- **Its own mints stay inside**: a thing only a writer's things reach draws only on their flow, however many of its places reference it.

**Demand** is what a payer holds, plus what it was refused and has not taken back (its mark), plus an ask. Giving way and taking back leave it unchanged, so shares do not move when the rule acts, only when wants do.

**Cost.** A vertex with one wanting child passes its flow on and is skipped, so a writer chaining strongs adds no work. Each vertex keeps its children ordered by held (the furthest over the water level is the one holding most among those wanting more than the level) and by slot time served: an ask, a release or a give-way walks one path, O(branching depth × log fan-out). A thing with several referrers re-solves the region below the referrers' nearest common place on a change there, in proportion to the strongs entering that region from other places; each such strong is a stamped entry its writer pays for.

## Kept holdings and turns
Two kinds of sheddable holding, each with its own rule.
- **Kept**: whatever outlives one step: final and recoverable holdings. Shared by max-min (Shares) over the room less one per-connection minimum M, so kept holdings never take the last M and some turn can always run.
- **Turns**: a connection's **floor** F (transport and session state with no receive credit beyond the step) while open, and one **step** S while it is under way: one frame in (`MAX_MESSAGE`), one reply out (`REPLY_BUDGET` and its frame), one message in hand applied. **M = F + S is the per-connection minimum**, derived from protocol constants, not picked.

**The minimum-progress decision.** Progress needs a step, and a step is bounded only if nothing per connection grows with data. So every per-connection holding is inside S (one message, one page), kept (charged to the payer in storage, under its share), or resumable work whose progress is kept when the connection closes. No constant covers a 2^22-entry filter or a listing of any S, and a minimum counted as fixed lets each stranger connection shrink every class's room (`floor-fixed`). Making the protocol resumable costs the spec changes below and removes close-and-redo loops entirely.

**Slots.** The room not kept holds K = (room − kept) / M steps at once, at least one (the reserve). K is shared by the same filling, with each place's demand the steps its payers want or run: a place **owns** the whole part of its share. A step runs on an owned slot of every place above it if one is free, else on a **shared** slot (the slots no place owns whole). A step's slot is judged again as shares move (oldest steps keep owned slots first).

**Completion is in the peer's hands, so a step ends by the stall rule.** A step under way is an answer its peer owes in the sense of spec/sync-streams.md §1 Stall (the rest of a frame, taking the bytes of a reply, a body announced): a step whose owed bytes stop moving for the stall time closes its connection. A trickling peer keeps bytes moving, so moving alone bounds nothing: **a step on an owned slot holds it while it moves** (a trickler holds only its own place's slots), and **a step on a shared slot holds it at most the stall time once another waits**, counted by the stall clock from when it held the slot shared. Resumable work loses one step, never progress. An honest step on a shared slot under contention must cross within the stall time; one that cannot progresses once its place owns a slot (`bytes-only` shows the alternative starves every place sharing that slot).

**Fair queueing of slot time.** The next turn goes top down to the child that has held slots least (a child coming back is lifted to its least-served waiting sibling, so idle time banks nothing). Counting slot time, not turns, makes a trickled turn cost its place the time it held (`count-turns`). The head opens (a connection opens with its first step: M at once) or steps; if the room lacks it, idle connections close, the most served first. Outside its turn a connection takes nothing: no QUIC credit, no Pull, no frame read. A payer's wait for a turn is bounded by its place's fraction of slot time, whatever the adversary splits into or how it trickles (the model's P5).

## The rule
- **Kept ask**: granted if it fits the room and its tier's room. Else room is made: idle connections close (most served first), then the payer furthest over its share gives way, top down, but only a payer **more than one item further over its share than the asker** (giving way never leaves the giver more deprived than the taker was, so no two payers swap an item back and forth). A final ask takes recoverable items first. Else refused: the item joins the payer's mark, with the listing position of its first refused item.
- **Give way**: an item refused for room (as the peer budget does now), a record evicted (storage give-way only, below), a unit's entries, a cache emptied; told by what exists (code 12 and `full`, spec/sync-streams.md §4 Full; a close; a missed Resume). No new message.
- **Owed**: a mark is owed once one item of it would be granted (room, or a payer more than one item further over its share than the marked one: the top-down victim, per vertex the child holding most), **or once an input of the verdicts on its unit moved** (notes/convergence-design.md point 4). The source is pulled again from the mark's first refused position; a move during the pass owes one more pass. Marks are indexed per vertex by their payer's held, so a release finds what it wakes along one path, and a payer waiting on a turn is in the fair queue, not polled.

Bound at rest (the model's P2): a payer within its share holds at least its share less one item, the item size being its largest refused entry.

## Convergence: a give-way is a standing verdict
A give-way is a refusal "no room for payer p", judged against p's share; it stands only while that share stands and while the verdicts it hides stand (notes/convergence-design.md, the principle). A row the budget does not keep is an entry the node cannot judge again, so either trigger alone fails: by share alone an entry whose verdict turns take (becoming fixed or the unit's) is never seen at a crowded source (`share-only` fails P6); by input moves alone a source refused while room was short is never pulled once room returns (`input-only` fails P2). With both, each owing costs one pass per marked source from its first refused position, run in that source payer's own turns; P3 (no re-pull loop) holds once inputs stop moving. The re-pull's own state is inside S or kept, so taking a step changes nothing the owed test reads (`transient`). Nothing a source showed is lost silently: entries come back by the mark, a closed connection's peer reconnects and resumes, an evicted record is a first contact, a cache recomputes. What is lost for good is only a final holding, and only once no recoverable one could go (the tier order). An entry refused at A and fetched from B is charged to B, refused there for room with B's mark, and neither is owed until a share grows or an input moves.

## Protocol changes
- **A listing from the start** stores its position per page applied: the page's sealed cursor with its incarnation (convergence rule 2), durably with the record, and continues from there at the next connection. Deletes and restamps of entries already listed are later events past that cursor. A position older than `TOMBSTONE_LIFETIME` lists from the start, as `trimmed` is today. Presence rows written by a listing carry the listing they came from; at its end the rows it did not write are swept. The requester holds one page in memory; one cursor per record and unit is the record's charge. Changes spec/sync-streams.md §4 Applying ("stores no cursor ... until it is read to its end").
- **A filter generation arriving** goes page by page into the record's filter in storage, tested per page against the beacons in that page's range; Resume names the generation and the page reached, and the sender continues from there. A first-contact filter in a squeezed stranger record is tested per page and dropped, which still opens. Changes spec/sync-opens.md §5 and spec/wire.md §11.2 Resume.
- **A returning dialer is placed at its handshake.** A dialer holding a record naming the node thing whose `dial.0` entry it dials authenticates its QUIC connection with a key derived from that record's pair key, in place of a fresh one; the listener finds the record by that key and places the connection at the record's places before its first frame. TLS 1.3 sends the client key encrypted, so only the listener, which holds the record, can link the connections. The record is honoured as today, only once Prove shows a thing it names; else the connection falls back to strangers. Only first contacts compete as strangers, the inherent unauthenticated case. Changes spec/sync-transport.md §2 ("a client's is fresh per connection") and spec/sync-opens.md §3.
- **Messages in hand**: a requester holds one message in hand per step; more only within share. `REPORT_WINDOW` stays the bound peers rely on.

## Memory and storage
Two resources, two totals, one graph and one rule. Each holding is counted in the resource it uses: a record's rows in storage, its in-memory copy in memory; durable charged entries in storage, ephemeral ones in memory (splitting `peer_bytes`). The step in storage is one message's rows.
- **Memory give-way only unloads what reloads on demand**: a record's member index is read again from storage, so its waits (spec/sync-set.md §3) and its sourcing of S stand. Only storage give-way evicts a record, dropping it to a first contact.
- Counting: each holder counts its holdings at a cost estimate (as `entries::overhead` and `MEM_ROW_COST` do). A counting global allocator gives the true heap total; the status view shows total, fixed, each tier and class, the largest payers and the uncounted gap. A count test at n and 10n (connections, units, entries, listings, cross strongs) asserts the gap and the per-ask work do not grow with n.

## Where it lives, configuration
- One service, `osis_base::budget`, one per node, handed to each subsystem; payers registered by the subsystem owning their lifetime (transport for connections before a session, opens for sources, store for units, each cache itself) with a give-way callback; the budget never reaches into a subsystem's state. Its graph mirrors the closure's held strongs: the engine tells it each strong added or gone.
- Node configuration sets `memory` and `storage` in `caps^.0`'s `policy` (spec/sync-set.md §1), local policy. Default totals are facts, read continuously: the process's memory limit (cgroup) or available memory, and the store volume's free space (question 3).

## What it removes and adds
Removed or derived: `IN_BOUND`, `OUT_BOUND`, `MAX_INCOMING`, `RECORD_BUDGET` and its LRU order, `Policy::peer_bytes`, `entries`, `bytes`, `total_bytes`, `memory_bytes`, `memory_total`, `unit_cache_bytes`, `node_cache`, `spill_bytes`, `DISCOVERED_KEEP`, fixed QUIC windows (`STREAM_WINDOW`/`CONN_WINDOW` become the step's credit), a record splitting its charge evenly over its opens. Spec: sync-transport §5 Served connections, sync-store §5 Peer budget and Caps, sync-opens §3 record budget, sync-streams §4 Full's "cap that refused", sync-hostile §1-§2 memory clauses; their notes/arbitrary-values-table.md rows. The issue's "Sync memory the caps do not count" closes.

Kept: `MAX_*` wire and decode bounds, `REPORT_WINDOW` and the unanswered windows (protocol constants), the stall time (now also a shared slot's length), the deposit budget's spec'd minimum (a floor on the deposits child), per-thing `things` caps (the user's limit on a payer). `units::Tree` stays for what sync uses it for; the budget does not read its parents.

Added: the budget service and its graph; a payer handle in transport, session, opens, streams, store, engine waits and the caches; the counting allocator and status view; two config fields; resumable listings and filter generations; the handshake key.

## The model
core/test/budget-model/model.py (its docstring: rules, properties, controls; run under `tools/heavy`). One resource; payers under a graph of places: honest things joined by strongs that move early on, a hostile writer's thing tA (its tid ground lowest) that mints Sybil things and adds strongs to honest things, a may-grant holder at an honest thing minting grantees, a stranger flood (connections cost nothing), returning dialers, client sessions. Adversary steps finish, stall or trickle; honest steps finish within the stall time unless their link dies; judgement inputs move early on, each turning a refused entry of an honest source to take. Properties: P1 nothing within share gives way (a connection closes only idle, stalled, or past the stall time on a shared slot); P2 every honest payer ends within one item of its share over the reference graph (no adversary strongs into honest things, grantees under their granter, returning dialers at their record's place); P3 no honest re-pull in the last half; P4 every honest payer completes its work; P5 no honest payer waits for a turn longer than 4 stall times over its slot-time fraction in the reference graph; P6 every entry turned take is taken. The design passes 100 worlds (about 1600 CPU-s for all 18 runs); each control fails (failing worlds of 100; the weak counts, 1 to 5, are where the model's worlds rarely reach the case):
| Control | Fails |
|---|---|
| `flat` (a payer per source) | P2 (5), P5 (38): Sybils shrink honest shares |
| `floor-fixed` (the floor counted as fixed) | P4 (35), P6 (47): stranger connections shrink every class |
| `transient` (re-pull state outside S, unseen by the owed test) | P3 (59): the self-induced re-pull loop |
| `holding-demand` (shares from holdings) | P2 (3): a refused payer's need is unseen |
| `largest-victim` | P1 (95) |
| `any-over` (any payer over share gives way) | P3 (76): one-item swaps cycle |
| `no-reserve` (kept may fill the room) | P4 (46): no turn can run |
| `instant-turns` (turns to the furthest under share now) | P4 (51): below M, honest payers never get a turn |
| `nonresumable` (a close loses that connection's work) | P4 (57): close-and-redo |
| `bytes-only` (a shared slot held while bytes move) | P4 (72): tricklers hold the shared slots |
| `no-class-cap` (a turn whenever room fits) | P4 (74): stuck steps fill the room |
| `spanning-tree` (one parent, re-attached to the lowest-tid referrer) | P2 (11), P5 (6): capture |
| `grantee-flat` (grantees beside honest holders) | P2 (5), P5 (4): Sybils one level in |
| `late-place` (a returning dialer a stranger until Resume) | P5 (3): the flood sets its wait |
| `count-turns` (fair queueing by turns) | P3 (3): trickled turns starve their siblings' passes |
| `share-only` (marks owed by share alone) | P6 (74): a verdict turned take is never seen |
| `input-only` (marks owed by input moves alone) | P2 (1): room come back is never used |

The stall rule closing a dead step has no control: with shared slots bounded, a dead step holds only its own place's owned slot, so the model's other payers never need it; it serves that place's siblings and the dead connection's own payer. The tier order (Fixed, final, recoverable, caches) is not modelled: it is a priority, not a sharing rule.

## Build plan
Each lands alone.
1. **Service and view**: `osis_base::budget` (the graph from held strongs, progressive filling with pooled vertices and single-child skipping, tiers, kept asks with the gap rule, marks as demand indexed per vertex, slots and fair queueing of slot time), counting allocator, status view, config fields. Unit tests per model property, each with its control.
2. **Resumable protocol and the handshake key** (spec first): listing positions as sealed cursors per page with listing-tagged presence rows; filter pages to the record with Resume continuing a generation; the dial key derived from the pair key. Independent of 1.
3. **Sources' memory** (after 1, 2): transport floors and credit, session steps on owned or shared slots with the stall rule (`IN_BOUND`, `OUT_BOUND`, `MAX_INCOMING` go), opens and streams charged at their source's places (holder path, may-grant granter); strangers, client sessions, dial classes. Count test of the gap at n and 10n connections.
4. **Records and the peer budget** (after 3): `RECORD_BUDGET` and `peer_bytes` go; records at their places per resource; memory give-way unloads, storage give-way evicts; marks owed by share or input move, with notes/convergence-design.md piece 2. Fixes issues/stranger-records-evict-honest.md.
5. **Units**: `store::Policy` caps become the unit's children in the final tier, split by side while a fight is held; engine waits and loose records charged to their entry's payer.
6. **Caches**: pager caches, spill, stale memo answers on free room.
7. **Spec**: the rule as a property in spec/sync-hostile.md §1-§2 (with the writer bound) and sync-transport §5.

## Questions for Tess
1. **Final before recoverable.** Under disk pressure a store's stamped entries (maybe the last copy, their writers offline) give way only once no record, row or stranger record could go. The cost: a writer filling its unit's share pushes honest peers' records out, so they reconnect as first contacts and list everything again (bandwidth and work, never data). The alternative, one fair share over both, keeps records and lets a stranger flood delete a store's only copies within its class's share. Recommended: final first.
2. **The top of the graph.** Closure, strangers, client sessions and the dial classes are equal siblings: under contention strangers get one sibling's part of the room and of slot time whatever their number. Equal is the only weight that is not a pick, but which classes sit at the top is a choice (strangers inside the closure's share would get less). Recommended: as listed.
3. **Default totals.** Machine facts (memory limit, free disk) read continuously, so nothing sheds until the machine is short, versus requiring the operator to set them. Recommended: facts, overridden by set totals.

## Answered review findings
First review: Sybils inside standing (the graph follows where the node holds a peer, any depth); dialing gives no standing; the per-connection minimum is the payer's, F + S; self-induced re-pull (`transient`); demand counts refused items; memory give-way unloads only; deposits are the unit's children; client sessions their own class; writers grow fixed (the hostile bound); granularity within one item; caches hold bytes only; default totals read continuously; stranger records evicting honest ones (piece 4).

Second review (verdict: build with named fixes):
1. Slow steps: a step ends by the stall rule; owned slots per place hold while moving, shared slots at most the stall time; fair queueing counts slot time (Kept holdings and turns; `bytes-only`, `no-class-cap`, `count-turns`).
2. Capture: no parent to capture. Every held strong is a place and a strong takes only from its writer's place (Shares; `spanning-tree`). A dominator tree was not used: things held through several branches would need groups per branch set, up to 2^a for a writer of a branches.
3. May-grant: a grantee sits under its granter's group (`grantee-flat`).
4. Stranger flood: a returning dialer is placed at its handshake (Protocol changes; `late-place`).
5. Row marks: one rule, owed by share or input move, in both notes (Convergence; `share-only`, `input-only`).
6. Disk pressure: tiers, caches on free room (question 1).
7. Fights at a store: the stamped child splits by side.
8. Cost: single-child vertices skipped, per-vertex ordering by held, pooled regions in proportion to cross strongs.
9. Listing positions: sealed cursors with incarnation; the tombstone-lifetime bound.
10. The model now takes the graph, step completion, may-grant, floods and judgement inputs as the adversary's or as moving.
