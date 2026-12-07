# Resource budget: every holding has a payer
> Summary: Proposal answering issues/resource-limits.md, not built: one node-wide budget per resource (memory, storage) set by node configuration; every sheddable holding charged to one payer at the place in one tree where the node holds it (the node closure's spanning tree, then the sharing point, the proof's holder path, the record; strangers, client sessions and caches beside it), equal weights; kept holdings shared max-min over the room less one per-connection minimum, progress by turns under hierarchical fair queueing, all per-connection work resumable; a give-way is a standing verdict owed back by water level. Places probed, the tree and who can mint what in it, the rule, protocol changes for resumability, the model (core/test/budget-model) and its controls, removals, build order, questions for Tess, answered review findings, second review findings (build with named fixes).

## The principle
**Every byte a node holds for something other than what it promises to hold is charged to one payer, at the place where the node holds it, and a payer gives way only to one further under its fair share.** Fair share is max-min (water-filling) over one tree of classes with equal weights at each level, so the only picked numbers are the configured totals; every per-place cap becomes a payer's share at that moment. A party's use is bounded by the shares of the places it can make the node hold something; what it mints inside one place splits that place's share, never another's.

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
| `Known` rows | presence, heads, refusals | a record's under `RECORD_BUDGET`; a connection's none | kept, the source's |
| `deposits::Offers` | per connection and key | per connection × units | kept, the source's |
| peer budget (`over_peer_budget`) | unstamped entries giving nothing held, durable and ephemeral in one number | `peer_bytes` 64 MiB per source, sources unbounded | kept, split by resource |
| records (`osis-store` record) | rows of every module | `RECORD_BUDGET` 256 MiB, LRU | kept, the record's place |
| engine `waits::Loose`, `apply/walks.rs` frontiers | loose records, a waiting slot's frontier | through their carriers | kept, the carrier entry's payer |
| kept units, deposits | entries, tombstones, ephemeral entries, deposits | `store::Policy` caps, deposit budget | kept, the unit's place |
| `memo::Memo`, pager | stale answers, unit cache, node cache, spill | `SWEEP`, `unit_cache_bytes`, `node_cache`, `spill_bytes` | caches |
| `driver::dials` discovered | LAN-discovered addresses | `DISCOVERED_KEEP` 1024 | kept, the discovered class |

## Fixed and sheddable
- **Fixed**: what the node promises to hold: entries of units it reads and what the engine derives from them (current memo answers, decoded state), its own writes, role entries (spec/sync-store.md §6). Counted, never shed. Fixed beyond the total is reported (status: over budget); everything sheddable goes to its floor and sync runs in turns; no promise is broken to fit. A writer of a thing the node reads can always make it read more (strongs to new things granting it read), so the hostile bound is "the shares of the places a party reaches, unless it writes what the node reads".
- **Sheddable**: everything else, each under one payer. A holding derived from another (a frontier, a loose record, a `Known` row) is charged to that holding's payer and moves with it, as charges move today at `gone`/`heir`. Nothing per connection is fixed: a connection's floor and step are its payer's.

## The tree: where the node holds it
One tree, the same for each resource; every leaf is a payer, every inner vertex a class, siblings equal.
- **Closure**: the node closure's spanning tree of the sync set (`units::Tree`, `Closure::synced`) from the node root. Each thing vertex T has as children, beside its child things:
  - **T's unit**, split into stamped, deposits and ephemeral (so depositors never crowd stamped entries; the deposit budget's spec'd minimum is a floor on the deposits child).
  - **T's sources**, where T is a sharing point: grouped by the proof's holder path into T, hop by hop (T's roster holder, that holder's holder, down to the proven node thing; spec/sync-opens.md §2 claimed paths), then the record. An open with no proven path to T goes to T's unproven group. A record with several opens splits its charge evenly over them.
  - **T's dials**: a connection this node dialed to a `dial.0` entry of T, before any open stands.
- **Strangers**: every source with no open: connections before their record is found at Resume or an open stands, records holding no open, transport connections that never start a session (the transport charges them). Per source.
- **Client sessions**: the main session and each client thing (spec/sync-transport.md §6); they prove nothing and open nothing.
- **Dials elsewhere**: configured addresses, LAN discovery: a class each, until an open stands.
- **Caches**: pager caches, spill, stale memo answers. Shed silently.

A source moves when its standing does: at Resume a returning peer's record names its place; an open standing moves the connection under the sharing point; the last open ending moves it to strangers.

**Who can mint what.** A payer is cheap to make only below some place, and lands there:
| Party | Mints | Lands |
|---|---|---|
| anyone | connections, fresh node things, records sharing nothing | strangers |
| an account holder | node things on its account | under each sharing point, the account's holder group |
| a redeemer of a published link | joiners on K (spec/links.md §2: L grants each joiner on K) | under the target, K's group |
| an admin of a holder H | holders below H | below H's group |
| a writer of T | sharing points and kept units (strongs from T to things granting the node a role) | T's subtree |
| a dial list writer | `dial.0` entries | T's dials, T the thing listing them |

So equal weights give a group of a thousand peers what a group of one gets: any other weight is a picked number.

**The spanning tree's parent** is stable: a vertex keeps its parent while that strong stands (`Tree::set_parent` only at hold and at re-attach); a strong added later never moves it. When the parent strong goes, the vertex re-attaches to the first other referrer found. A writer of T who knows an honest thing's tid can so capture it once its honest parent strong goes, and crowd its sources with T's own; nothing else moves it. Stated as the property's limit (question 3).

## Kept holdings and turns
Two kinds of sheddable holding, each with its own rule.
- **Kept**: whatever outlives one step: charged entries, rows, records, a record's filter, deposits, unit entries kept unread, caches. Shared by max-min over the room less one per-connection minimum M, so kept holdings never take the last M and some turn can always run.
- **Turns**: a connection's **floor** F (transport and session state with no receive credit beyond the step) while open, and one **step** S while it is under way: one frame in (`MAX_MESSAGE`), one reply out (`REPLY_BUDGET` and its frame), one message in hand applied. **M = F + S is the per-connection minimum**: the least a payer must hold to progress at all. It is derived from protocol constants, not picked.

**The minimum-progress decision.** Progress needs a step, and a step is bounded only if nothing per connection grows with data. So every per-connection holding is either inside S (one message, one page) or kept (charged to the payer in storage, under its share) or resumable work whose progress is kept when the connection closes. A bigger fixed minimum was rejected: no constant covers a 2^22-entry filter or a listing of any S, and a minimum counted as fixed lets each stranger connection shrink every class's room. Making the protocol resumable costs two spec changes (below) and removes the class of close-and-redo loops entirely.

Turns are time-shared, not shared by size: when shares are below M, max-min by holding never lets anyone step. The next turn goes by **hierarchical fair queueing** over the same tree: top down, to the child that has had the fewest steps (a child coming back is lifted to its least-served waiting sibling, so idle time banks nothing). The head opens (a connection opens with its first step: M at once) or steps; if the room lacks it, idle connections close, the most served first. A step under way always completes. Outside its turn a connection takes nothing: no QUIC credit, no Pull, no frame read. A peer waiting longer than its stall time closes the connection (spec/sync-streams.md §1 Stall) and comes back; with resumable work that costs a handshake, never progress.

## The rule
- **Demand**: what a payer holds, plus what it was refused and has not taken back (its mark), plus an ask. Giving way and taking back leave it unchanged, so shares do not move when the rule acts, only when wants do.
- **Kept ask**: granted if it fits the room and the kept room (total less fixed less M). Else room is made: idle connections close (most served first), then the payer furthest over its share gives way, top down, but only a payer **more than one item further over its share than the asker** (giving way never leaves the giver more deprived than the taker was, so no two payers swap an item back and forth). Else refused: the item joins the payer's mark.
- **Give way**: an item refused for room (as the peer budget does now), a record evicted (storage give-way only, below), a unit's entries, a cache emptied; told by what exists (code 12 and `full`, spec/sync-streams.md §4 Full; a close; a missed Resume). No new message.
- **Owed**: a mark is owed once one item of it would be granted; the source is pulled again, from where its resumable listing stands. Marks are indexed by the water level at which each comes owed, so a release finds what it wakes in O(log payers + woken), and a payer waiting on a turn is in the fair queue, not polled.
- **Cost**: water-filling per tree vertex with payers ordered by demand: an ask or release costs O(depth × log fan-out).

Bound at rest (the model's P2): a payer within its share holds at least its share less one item, the item size being its largest refused entry; that is the granularity a payer holding indivisible entries cannot do better than.

## Protocol changes for resumability
- **A listing from the start** stores its position per page applied, durably with the record, and continues from there at the next connection (a position below the deletion horizon: from the start, as `trimmed` is today). Presence rows written by a listing carry the listing they came from; at its end the rows the listing did not write are swept. The requester holds one page in memory; the rest is the record's storage charge. Joins already keep a position per page. Changes spec/sync-streams.md §4 Applying ("stores no cursor ... until it is read to its end").
- **A filter generation arriving** goes page by page into the record's filter in storage (as a record's filter is already kept between connections), tested per page against the beacons in that page's range; Resume names the generation and the page reached, and the sender continues from there. Changes spec/sync-opens.md §5 and spec/wire.md §11.2 Resume.
- **Messages in hand**: a requester holds one message in hand per step; more only within share. `REPORT_WINDOW` stays the bound peers rely on.

## Convergence: a give-way is a standing verdict
A give-way is a refusal "no room for payer p", judged against p's share; it stands only while that share stands (notes/convergence-design.md, the principle). Today's Full mark already has this shape; under the budget its "cap that refused" is the payer's share, and the mark keeps the refused total as demand. Nothing a source showed is lost silently: entries come back by the mark, a closed connection's peer reconnects and resumes, an evicted record is a first contact, a cache recomputes. No re-pull loops on itself: the re-pull's own state is inside S or kept, so taking a step changes nothing the owed test reads; with no input moved, a refused source is not pulled again (the model's `transient` control fails exactly this). An entry refused at A and fetched from B is charged to B, refused there for room with B's mark, and neither is owed until a share grows.

## Memory and storage
Two resources, two totals, one tree and one rule. Each holding is counted in the resource it uses: a record's rows in storage, its in-memory copy in memory; durable charged entries in storage, ephemeral ones in memory (splitting `peer_bytes`). The step in storage is one message's rows.
- **Memory give-way only unloads what reloads on demand**: a record's member index is read again from storage, so its waits (spec/sync-set.md §3) and its sourcing of S stand. Only storage give-way evicts a record, dropping it to a first contact.
- Counting: each holder counts its holdings at a cost estimate (as `entries::overhead` and `MEM_ROW_COST` do). A counting global allocator gives the true heap total; the status view shows total, fixed, each class, the largest payers and the uncounted gap. A count test at n and 10n (connections, units, entries, listings) asserts the gap does not grow with n.

## Where it lives, configuration
- One service, `osis_base::budget`, one per node, handed to each subsystem; payers registered by the subsystem owning their lifetime (transport for connections before a session, opens for sources, store for units, each cache itself) with a give-way callback; the budget never reaches into a subsystem's state. Its tree mirrors the closure's: the engine tells it each vertex's parent as `Tree` changes.
- Node configuration sets `memory` and `storage` in `caps^.0`'s `policy` (spec/sync-set.md §1), local policy. Default totals are facts, read continuously: the process's memory limit (cgroup) or available memory, and the store volume's free space (question 2).

## What it removes and adds
Removed or derived: `IN_BOUND`, `OUT_BOUND`, `MAX_INCOMING`, `RECORD_BUDGET` and its LRU order, `Policy::peer_bytes`, `entries`, `bytes`, `total_bytes`, `memory_bytes`, `memory_total`, `unit_cache_bytes`, `node_cache`, `spill_bytes`, `DISCOVERED_KEEP`, fixed QUIC windows (`STREAM_WINDOW`/`CONN_WINDOW` become the step's credit). Spec: sync-transport §5 Served connections, sync-store §5 Peer budget and Caps, sync-opens §3 record budget, sync-streams §4 Full's "cap that refused", sync-hostile §1-§2 memory clauses; their notes/arbitrary-values-table.md rows. The issue's "Sync memory the caps do not count" closes.

Kept: `MAX_*` wire and decode bounds, `REPORT_WINDOW` and the unanswered windows (protocol constants), the deposit budget's spec'd minimum (a floor on the deposits child), per-thing `things` caps (the user's limit on a payer).

Added: the budget service and its tree; a payer handle in transport, session, opens, streams, store, engine waits and the caches; the counting allocator and status view; two config fields; resumable listings and filter generations.

## The model
core/test/budget-model/model.py (its docstring: rules, properties, controls; run under `tools/heavy`). One resource, payers in a tree with honest sharing points, a client, a hostile writer's subtree and strangers; the adversary splits into up to 12 Sybils, then a fixed phase runs to a horizon. Properties: P1 nothing within share gives way; P2 every honest payer ends within one item of its share by the design tree, whatever the adversary split into or held; P3 honest payers settle (no give-way or re-pull in the last half); P4 every honest payer completes its work. The design passes 100 worlds (about 400 CPU-s); each control fails (worlds of 100):
| Control | Fails |
|---|---|
| `flat` (a payer per source) | P2 (62): Sybils shrink honest shares |
| `floor-fixed` (the floor counted as fixed) | P2, P3 (13): stranger connections shrink every class |
| `transient` (re-pull state outside S, unseen by the owed test) | P3 (23): the self-induced re-pull loop |
| `holding-demand` (shares from holdings) | P2 (16): a refused payer's need is unseen |
| `largest-victim` | P1 (97) |
| `any-over` (any payer over share gives way) | P3 (71): one-item swaps cycle |
| `no-reserve` (kept may fill the room) | P4 (51): no turn can run |
| `instant-turns` (turns to the furthest under share now) | P4 (26): below M, honest payers never get a turn |
| `nonresumable` (a close loses that connection's work) | P3 (78): close-and-redo |

The model found three rules the first draft lacked: the kept room less M, demand counting refused items, and fair queueing for turns (shares below M never let anyone step).

## Build plan
Each lands alone.
1. **Service and view**: `osis_base::budget` (tree, water-filling, kept asks with the gap rule, marks as demand indexed by level, fair-queued turns), counting allocator, status view, config fields. Unit tests per model property, each with its control.
2. **Resumable protocol** (spec first): listing positions per page with listing-tagged presence rows; filter pages to the record with Resume continuing a generation. Independent of 1.
3. **Sources' memory** (after 1, 2): transport floors and credit, session steps (`IN_BOUND`, `OUT_BOUND`, `MAX_INCOMING` go), opens and streams charged to their source at its place; strangers, client sessions, dial classes. Count test of the gap at n and 10n connections.
4. **Records and the peer budget** (after 3): `RECORD_BUDGET` and `peer_bytes` go; records at their place per resource; memory give-way unloads, storage give-way evicts; Full marks owed by share. Fixes issues/stranger-records-evict-honest.md.
5. **Units**: `store::Policy` caps become the unit's children; engine waits and loose records charged to their entry's payer.
6. **Caches**: pager caches, spill, stale memo answers.
7. **Spec**: the rule as a property in spec/sync-hostile.md §1-§2 (with the writer bound) and sync-transport §5.

## Questions for Tess
1. **Tree shape at the top.** Closure, strangers, client sessions, caches and the dial classes are equal siblings: under contention strangers get a fifth of the room whatever their number, and so do caches. Equal is the only weight that is not a pick, but which classes sit at the top is a choice (strangers inside the closure's share would get less; caches beside units would get more). Recommended: as listed.
2. **Default totals.** Machine facts (memory limit, free disk) read continuously, so nothing sheds until the machine is short, versus requiring the operator to set them. Recommended: facts, overridden by set totals.
3. **The spanning tree's parent.** Stable (above): a writer whose strong to a thing remains when its honest parent strong goes captures that thing's sources into its own subtree. A deterministic parent (the referrer nearest the root) closes this but moves a subtree on every nearer strong and costs depth upkeep on every change. Recommended: stable, the limit stated in spec/sync-hostile.md §2.

## Answered review findings
1. Sybil inside standing: the tree follows where the node holds a peer, any depth (The tree); units follow it too, since a writer can mint kept units as well as sharing points.
2. Dialed means standing: dialing gives no standing; a dial is charged where its address was learned.
3. The per-connection minimum: charged to its payer, derived as F + S; per-connection work bounded by S or kept or resumable (Kept holdings and turns, Protocol changes).
4. Self-induced re-pull: re-pull state lives inside S or kept; the model's `transient` control.
5. Shares as an input: demand counts refused items and stays put under give-way; marks indexed by level; waiting turns in the fair queue.
6. Record memory: memory give-way unloads only; storage evicts.
7. Deposits: the unit's children.
8. Client sessions: their own class.
9. Writers grow fixed: the hostile bound states it (Fixed and sheddable).
10. Fragmented room, granularity: within one item of share (The rule).
11. Caches: CPU and work are outside the budget; bytes held only.
12. Default totals: read continuously (question 2).
13. The found bug: fixed by piece 4 once the tree places records (records sharing nothing are strangers; an account's extra node things land in that account's group).

## Second adversarial review
Unanchored: read against the model and principles before the answered findings. Code facts checked: `units::Tree::detach` re-attaches to the first held referrer in `g.inn` order, a `BTreeSet` of (kind, tid), so lowest tid first; a tid is BLAKE3 of the creation record (spec/data-model.md §1), so grindable; holder paths are bounded by `MAX_PATH_THINGS`, closure depth is not; a may-grant holder adds holders on T (spec/permissions.md §2); a dialer's TLS key is fresh per connection and Resume comes after Prove (spec/sync-transport.md §2, spec/wire.md §11.2); node log events take the next position, so a stored listing cursor sees later events of entries it already listed (core/store/src/nodelog.rs).

| # | Scenario | What breaks | Severity |
|---|---|---|---|
| 1 | Slow step: a stranger (or any payer) takes its turn and trickles its frame, withholds credit for the reply, or announces bodies nobody serves. "A step under way always completes" and P1 forbids closing it. | Completion is in the peer's hands. Each such step holds M forever; strangers get every fifth turn, so the room fills with stuck steps, including the one reserved M, and no honest turn runs. The model makes `finish` a scheduler move the adversary cannot delay; with adversary steps never finishing, the design fails P4 in 19 of 30 worlds and P2 in 3 (variant patching `run_one`, seeds 0-29). | fatal as written, fixable inside: a step not moving within the stall time is abandoned (resumable work loses one step, never progress; P1 becomes "a moving step"), and a turn starts only while its class's steps under way fit the class's share of the turn room, so stuck steps never exceed a class's share. Model both. |
| 2 | Capture, made reliable: a writer of T grinds T's tid low (16 zero bits is 2^16 hashes) and adds strongs from T to the user's things. Any honest move (strong from P removed, from Q added) re-attaches the thing to T, the lowest-tid held referrer; Q's later strong never moves it back. | The thing's sources, unit and subtree become one child of T beside T's mints: the user's own things crowded by an attacker whenever the user reorganises. Also incidental dependence (tid order, settle order, history): two nodes with one closure get different shares. The stated "limit" contradicts the principles (No "limits", No incidental dependence). Q3's nearest-root option captures at once for a writer at equal or shallower depth. | fixable inside, needs a model: place a thing under its **immediate dominator** (the deepest vertex every root path to it passes). An extra referrer only moves it up, never into the referrer's subtree; T captures only what T alone keeps held, which is T's place by the principle. Things hoisted above their referrers group at their dominator by the set of its child branches reaching them, so a writer of two branches cannot put mints beside honest siblings (its classes number at most its branch combinations). Upkeep: incremental dominators on strong add and remove, its cost counted at n and 10n; the existing detach search is the precedent. |
| 3 | A holder of `sync` with may-grant on T mints k things and grants each `sync` on T; its Sybil nodes prove paths through them. | Each lands as its own holder group at T's top, beside the honest holders: the flat-Sybil failure one level in. The who-can-mint table omits may-grant. | fixable inside: a may-grant grant's holder sits under the group of the path its grant write states (signed, fixed in the write); an admin of T crowding T's sources is trust, acceptable, and stated. |
| 4 | Stranger flood against a server whose users dial in (mobile, behind NAT). | A returning dialer is a stranger until Resume, several steps in, and the stranger class is fair per connection, which costs a flooder nothing: every dial-in user gets 1/n of a fifth of turns. Only this node's own dials have a class of their own. | fixable inside: place a returning dialer by its record from its first message (Resume's per-pair tag, unforgeable, before Prove), so only first contacts compete as strangers; first contacts under a flood is the inherent unauthenticated case, acceptable and stated. |
| 5 | Rows past share (notes/convergence-design.md, point 4): convergence owes a marked source a pull from the start at the next move of the node's inputs; this note owes marks only when a share grows. | Either rule alone fails. By share alone, an entry only that source shows whose verdict flips to take (becoming fixed or the unit's, not the record's) is never seen: convergence lost for any crowded source. By input move, every role commit pulls every marked source of the unit from the start and is refused again: the loop P3 forbids, work in proportion to listings, not change. The model has no judgement inputs. | fixable inside, a decision: a row mark is owed by share or by an input move on that unit, each costing one resumable listing per marked source; P3 holds once inputs stop moving, stated as such. Write the cost into both notes. |
| 6 | Disk full: a store's stamped entries of a unit whose writers are offline, versus caches and stranger records each within their top-level fifth. | P1 protects caches and stranger records within share while a store's sole copies give way, and that loss is final: "Nothing a source showed is lost silently" is false for a store's kept units. Every other give-way reloads, recomputes or is told again. | fixable inside: caches hold only free room (no share, giving way to any ask: no number picked); Q1 is restated with reversibility (stranger records are a first contact away; a store's entries may be the last copy). Tess. |
| 7 | A fight at a store (notes/forks-principle.md, The store): one side floods the unit. | The unit's stamped child is one payer, so one side's flood evicts entries only the other side takes, against "no side removes what only another takes". Already an open hole there (caps and floods at a store); the budget is where it closes. | fixable inside, low: while a fight is held, a kept unit's stamped child splits by side (an entry both sides take counts once, to both). |
| 8 | Cost claims. A writer chains strongs (depth d, one mint each); every ask in that subtree walks d. Separately, a mark is owed when "a payer more than one item further over share" exists anywhere (the model's `owed`, second branch): every leaf's share moves with any demand, so that test is global. | O(depth × log fan-out) with depth chosen by a writer; "O(log payers + woken)" is not shown for the relational branch, and the model computes everything from scratch each tick. | fixable inside: a vertex with one child splits nothing and is skipped (chains collapse); the owed test uses room or the top-down victim (per vertex, children ordered by held among those at the level), and the model is re-run with that rule. |
| 9 | Resumable listings: stale positions after the listed set changes; unbounded resume state. | Sound if the stored position is the page's sealed cursor (its incarnation included, convergence rule 2): later deletes and restamps of entries already listed are later events. State is one cursor per record and unit, the record's charge. A listing starved past `TOMBSTONE_LIFETIME` restarts from the start. A first-contact filter in a squeezed stranger record is tested per page and dropped, which still opens. | acceptable: name the cursor and the tombstone-lifetime bound in the protocol change. |
| 10 | What the model checks. | Sharing given the tree: paths are fixed (no moves, re-attach, Resume, open ending), Sybils go only where the who-can-mint table puts them, steps finish by the scheduler, one item size, no judgement inputs, no storage/memory split. Findings 1-3 and 5 are exactly the unchecked premises. The note's table has `nonresumable` failing P3; the code expects P3 or P4. | fixable inside: add the slow step (1), placement under moves (2) and may-grant (3) as model cases with controls before building piece 1. |

**Verdict: build with named fixes.** The principle holds: one payer per holding, max-min over places, turns by fair queueing, resumable work. Fix 1 (fatal as written) and 2-6 in the design and model before pieces 3-5; 7-10 alongside. Questions for Tess: finding 6 (reversibility at the top, folded into Q1) and finding 2 (Q3 replaced by the dominator rule).
