# Sync: overview
> Summary: Map of osis sync as built: principle, crates, the one step, how a write reaches a peer, where each spec area lives, and the index of the sync notes.

The rules: spec/sync.md (words, the two holdings, one principle per area) and spec/sync-*.md; byte layouts spec/wire.md. The properties they give: spec/sync.md §2, spec/sync-store.md §2 What a sync holder learns, spec/history.md Properties.

Where the spec is unclear, code the simplest reading behind one named function and write the reading into the spec or the module's note.

## Principle
The engine owns plaintext and every judgement of what a thing carries; sync owns ciphertext, connections and what peers showed. Sync reads the engine only through one facade of memo-backed queries and a few commands (`osis_engine::sync`, notes/sync-facade.md); the engine calls nothing of sync's. Every rule is driven by change: each module follows what it reads through `osis_base::memo::Effects` keys and feeds, so an idle node does no per-unit work and a change costs what it touched (spec/sync.md §2 Work in proportion to change).

One kind of node: whether a node reads data is a property of the pair (node, S). Per S a node holds it read (a read secret held: full judgement in `read`), as a stub (role entries alone, judged as read; The stub class below), kept in a blind store (sync secrets only: `unread` keeps it while a held sync secret derives its head's sync key), or not at all.

## Arriving early: one parking place
**Rule:** an item that arrives before what it needs parks under the one thing it awaits, and that thing arriving wakes only what is parked under it: nothing walks every waiting item, and no layer grows its own wait-and-retry. One rule, two forms, because the two sides await different kinds of thing:
- **Engine**: a pending commit awaits the engine's own rows (a record, a commit, a time, blobs, a thing's lists, the role inputs), which roll back with `pending`. Its stored copy is a key of the pend table (`apply::pend`): the verdict's recorded reads are what it awaits, so what moves one judges it again, and the copy is examined where the verdict moved off what its last examination found (notes/sync-facade.md Pending).
- **Sync**: what sync awaits is always a facade value, which `Effects` already follows by what each settle read: a waiting item is an `Effects` key whose last value read it, due exactly when what it awaits is written; no second index. Where many items await one value (a store entry that did not open, awaiting S's read secrets; one whose blob holds a missing part sealed, awaiting that part's thing's), the value is one key and the items are a set under it (`store::Follow::parked`), examined only when the key moves: O(items parked), never O(S's entries). What an entry waits for is a verdict over stamped reads (`store::Follow::parks`, an `Effects` key per entry of a read S): the entry, its commit held or pending (neither: it waits for S again), its blob noted, and what a blob naming no commit opened to (records noted under S, a linked blob the engine holds), so a commit held by another unit's entry of the same blob, or a pending copy going while its entry stays, re-parks it with nothing followed by hand; the index under each value is that verdict's act. idle.rs counts the parkings judged at n and 10n.

A failed read is no wait: `Effects::try_settle` records nothing and leaves the key due, and the error fails the step. Waits on a peer (an offer refused for now, a refused Pull) are back-offs and timers, not this rule: nothing local arrives to end them.

## The stub class
A thing held as a stub has its thing unit in the sync set as `Holding::Stub` (`Engine::thing_holdings`); the sync set maps each unit, its own thing's, to how it is held. A thing kept in a blind store has its thing unit there as `Holding::Stub` too, beside its kept unit (`ThingSync::Unread` lists both; `ThingSync::opened` gives the units judged as a reader judges), so a blind store serves its role entries to a stub or a wanted thing's asker with no reader about. Spec: spec/sync.md §3, spec/sync-opens.md §4 Source, spec/sync-streams.md §4.
- **The class says it**: each unit statement declares how its side holds S (`class`, spec/wire.md §11.2 Units: 0 reader, 1 store, 2 stub; `osis_proto::SourceClass`, `types::class_of`). A selector on `Pull` would tell the server only what to send; the class also tells every rule reading a source that this peer holds none of S's content (held elsewhere counts it by its stream alone, `status` `reported`; no Delete or deposit goes to it), on every connection and before any Pull. A class that moves closes the member and opens it again (notes/sync-opens.md, Class).
- **Served** (`streams::serve::as_stub`, `role_entry`): a stub source gets Added events and Fetch answers of role entries alone, no ephemeral listing and no relay-only blob (`relay::pass_on`); Deleted and head events go as to any member. A server keeping S in a blind store tells a role entry by its row (`Entry::role`, the domain its stamp or deposit signature verified under); one reading S by its own judgement (`Ground::role_entry`, `Engine::role_entry`: a record or list blob, or a blob of a `role_commit`).
- **Role entries are stamped as such** (spec/sync-store.md §6 Role entries; `read::live` `own_entry`, `restamp`, `deposit`): role commits, commits carrying a request, the blobs such a commit links, and record blobs. A store takes them outside its caps.
- **At the node holding a stub** every ask whether S is opened by a read secret answers as for a read (`Holding::opens`: credentials, taking and opening, parking, own entries, heads, record blobs, promotion, passes, stranding, status), since its sources show it role entries alone; it takes no relay-only blob. History completeness (`caught_up`) counts read units alone. Raised (kept in a blind store to read or stub, stub to read or kept in a blind store), S is pulled anew from every source (`Store::set_holdings`; notes/sync-streams.md, Pulled from the start).

## Crates
- **osis-sync** (core/sync): the node's connections, its store per unit and the judgement over them, as one sans-IO step. Modules, one per area, each owning its state and changing no other's: `session`, `opens`, `store`, `read`, `unread`, `leave`, `streams`, `deposits`, `redeem` (links being redeemed), `stranded` (Stranded reports), `status`, `life` (lifecycle duties, notes/sync-driver.md Duties), `driver`; `set` (the engine's sync set followed per key, which `leave` alone follows, and `SyncsFollow`, each module's cursor over the units this node syncs: the sync set plus leaving ones while they wait, notes/sync-leave.md); `types` (every type two modules share; a type one module owns and others only read lives in that module). A part not built does nothing (a wait on it is `Waiting::Never`); no path a test reaches panics. The tokio transport glue is behind the default `driver` feature, the crate's one feature set.
- **osis-engine**'s `sync` module (core/engine/src/sync): the facade.
- **osis-proto** (core/proto): codecs below sync (frames, Hello, proofs, messages and their limits, filters, relay gate, the client port's messages); no session or store (notes/sync-reasons.md, Wire).
- **osis-blob** (core/blob): blob prefix and wraps, heads, stamps and deposit signatures, holder keys, links.
- **osis-store**: the store primitives sync builds on (local rows, per-peer `record` rows under `RECORD_BUDGET`, `nodelog`, `changed`), and `CipherStore`, through which the engine keeps blob bytes in sync's store.
- **osis-transport**: connections below sync (notes/networking.md).
- **osis** holds a `Node` per handle and steps it from its driver task (notes/api-implementation.md).

## The one step
`Node::handle(input) -> Vec<Out>` is all of sync: route the input to its module, run the compaction trigger, settle every module (leave, store, unread, read, opens, deposits, redeem, stranded, streams, status, life) until none acted, flush opens' records, decide dials and keep-or-close, then emit sends, dials, closes and one wake. `apply(out, links)` alone carries outputs out. Inputs: a connection up or down, bytes, bytes the transport took, a wake, a discovery, and `Wrote` after the osis handle writes. Details and failure handling: notes/sync-driver.md.

## How a write reaches a peer
1. The app writes through the osis handle; the engine commits it and calls nothing; the handle calls `handle(Wrote)`.
2. `read` follows the engine's commit feed and, per (S, commit), the commit's bodies under S (`Engine::unit_bodies`), at each S its things decide (`body_units`) or whose certificates name it (`certified_units` at arrival, then the pairs `certified_feed` adds: a commit many units certify, an account's record, costs a new unit its pair alone); per (S, commit) it judges must-hold and logs an own entry (`seal_body`, stamped where this node writes S's head, else deposited) into the `store`, one transaction with its node-log event.
3. The store's entry and log changes are stamped. On each connection where S is in the shared set (`opens`), `streams` serves the peer's Pull from the node log filtered by the shared set; with the peer following, the event goes as a push under `follow` with `seq`, the body inline up to `INLINE_LIMIT` or fetched.
4. At the peer, `streams` applies messages in order once their bodies are held: a reader opens the entry (`Engine::open_entry`), which ingests the commit; a node keeping S in a blind store verifies the stamp and logs it. The peer stores its cursor only then and reports it in an Applied.
5. `status` at the writer sees the source caught up and, once the peer's stream showed the entry (or a reader reported a position past it), counts the commit held elsewhere.

## Spec areas in code
| spec | code |
|---|---|
| spec/sync-set.md (what a node syncs) | engine `sync/set.rs` (`sync_things`, `thing_sync`, `sync_set`, `sync_holder`), `released`; osis-sync `set.rs`; `leave` (what the node syncs, and leaving) |
| spec/sync-store.md (units, heads, entries, the store) | engine `per_unit`; `store` (entries, paths, caps, Delete) |
| spec/sync-opens.md (dials, proofs, records, the shared set) | `driver/dials.rs`, `session` (proofs), `opens` |
| spec/sync-judgement.md, spec/sync-compaction.md | `read` (reader), `unread` (kept in a blind store); engine `sync/facts.rs`, `bodies.rs`, retention |
| spec/sync-deposits.md | `deposits` |
| spec/sync-streams.md | `streams`, `session` (window, pushes) |
| spec/sync-status.md | `status`; engine `sync/held.rs` (passes, held elsewhere) |
| spec/sync.md §2 Bounded input | bounds in each module: `session` (per connection), `store` (caps, deposits), `opens` (records, filters) |
| spec/sync-transport.md | osis-transport, `driver/links.rs` |
| spec/wire.md §11 | osis-proto `msg`, `session` |

## The sync notes
- One per module (what its code does not explain: choices, bounds, reasons, what is not built): notes/sync-driver.md (driver and session), sync-opens.md, sync-store.md, sync-read.md, sync-unread.md (and what a node keeping S in a blind store learns), sync-leave.md, sync-streams.md, sync-deposits.md (deposits, redeem, stranded), sync-status.md.
- notes/sync-facade.md: the engine's facade, its parking place, the engine tables kept for sync. notes/node-closure.md: what the engine holds. notes/local-store.md: osis-store.
- notes/sync-test-harness.md: the one harness.
- Design reasons: notes/sync-reasons.md (nodes, blobs, units, stamps, wire, carriage: opens per sharing point, finding), notes/stubs.md (stubs, claims, heads, re-seal), notes/sync-convergence.md (judgement and deletion), notes/sync-opens.md (records, statements, opens as a verdict), notes/networking.md (transports, reachability, first contact), notes/growth.md (permanent growth); a rejected unit kept on purpose: notes/sync-unit-scope.md. The convergence redesign, partly built: notes/convergence-design.md.
- Open: issues/sync-unbuilt.md (every stub, per module), issues/sync-tests-owed.md, issues/privacy.md (defaults for Tess), and the `sync`-tagged issues.

## The osis API over sync
The handle holds the `Node`. `status`, `on_status_change` (status reads are stamped, so a memo over `Node::status` moves with it), `wait_synced` (`Node::wait`; a `Waiting::Stranded` fails `Error::Stranded`, a `Never` it never gives there fails `Invalid`), links and redeem (`Node::redeem`), keys shown by hand (`keys`, `grant_keys`), `listen`, `rotate_peer_address`, `Config::dial`, the client port (`PortEvent`), and `internals::ManualNet` (the API tests' in-memory fabric, one `Links` per node through `apply`) all run on it (notes/api.md Sync configuration and status). No peer list exists and units are internal: a thing syncs by being in the node closure (spec/sync-set.md §2).
