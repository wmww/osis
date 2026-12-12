# Ephemeral data
> Summary: Ephemeral data (`+` aspects): durable semantics held in memory, carried by sync like any commit; values that die with their author; why each rule beyond durable's exists.

Terms: **ephemeral** is for `+` aspects: shared with others, never stored. The rules are in spec/sync-compaction.md §2; this note says why, and how the engine and sync build them.

## Principle
Ephemeral data has the same semantics as durable data, just held in memory, with no exceptions. Every ephemeral rule is the durable rule, or follows from "held in memory": lost on a restart (sessions, counters and spent commits' headers go with it; a restarted node gets state back from holders like a joiner), never in a store. What follows from memory is listed below with its reason; the one rule kept beyond it is Superseded expiring writes; the one difference still open is issues/many-units-cost.md (ephemeral presence) (presence relearned per connection).

- Ephemeral = cheap and disposable, no never-touches-disk promise; independent of sync. Its history is "don't care" (neither purged nor kept unless a setting keeps it). Reuse the ordinary commit, delta, validity and sync paths unless clearly worse: some overhead when synced beats special cases or API complexity.
- The unit is the ephemeral aspect on a durable thing, declared in the schema.
- Synced ephemeral state is ordinary CRDT state held in memory by every holder: it survives while any holder keeps it, merges on reconnect (two people keep using a shared ephemeral window while one is offline), and a joiner gets it from any holder.
- Presence is not a lifetime of its own: a value that should die with its author is an expiring write its author renews (Values that live while their author is there).
- No exception to convergence: ephemeral state converges among the nodes holding it; author-tied values converge once their last write expires.

## What follows from memory
- **Spent commits are forgotten whole, header included** (spec/sync-compaction.md §2): memory follows live state, never the number of writes made. Durable forgets a commit only once a held cover covers every part of it, so a holder would otherwise keep a header for every write of an author that stopped or restarted before any cover came. So a copy of a forgotten commit arriving again applies and goes again, as one never received, and a forgotten commit is unknown to `revert`. A superseded one goes so too (Superseded expiring writes).
- **An invalid memory part drops as a durable one** (spec/history.md §10 Invalid), its commit kept known with no body until node-sync knows no entry of it, so valid again it is fetched: a held invalid part would let a reader fill a holder's memory until restart.
- **Own bodies under own covers, replaced ones too** (Memory commits, Covered drop rule): durable keeps only its own live deltas so (notes/engine-retention.md Own live bodies); memory keeps every own body, since a fallen memory snapshot leaves no record of what it covered to fetch back, and what brings covered writes back after the fall (Convergence) relies on each author still holding its own. Not a body under purge on replace: its author drops it under the replacer's cover as every holder does.
- **Purge-by `writer`**: any writer compacts, and the right to drop a body under a snapshot is the purge right (spec/history.md §2), so every ephemeral delta is purgeable by `writer`; the schema declares none. What history keeps is the thing's setting, as for durable aspects; kept history lasts while held.
- **Presence per connection**: a restarted peer lost its entries, so presence is learned anew from each join's listing of live memory entries. Per connection rather than per peer run is not forced: issues/many-units-cost.md (ephemeral presence).
- **Lowerings, rotations and addenda** name ephemeral commits as durable ones (spec/validity.md §1, §2): a lowering invalidates only the lowered node's ephemeral commits its author had not received, so one stamped after its author restarted invalidates them all.

## Model
**Kinds of aspect.** The key's markers decide, each independent (spec/data-model.md §2): `+` ephemeral or durable; `~` a signal (no current value, only written) or a value. `+~` is delivered only to currently connected nodes (anything a late joiner should see is ephemeral state). The writer's key decides the path; merge needs no schema. Core aspects are durable.

**New things are durable.** `create` puts the creation record in the write's durable commit. Rejected: drafts (a new thing held in memory until its first durable write): nothing needs them, while they cost a membership split, records in memory parts, a persistence fixpoint, freeing and draft undo.

**Holders.** A node holds the ephemeral state of the things it writes or receives: every node syncing a unit whose closure holds the thing, and the nodes keeping its units in a blind store, while they run.

**Roles and validity.** Ephemeral writes need what the durable write would need; readers cannot write ephemeral data. Synced ephemeral commits are judged like compaction snapshots (spec/validity.md §2.7) and un-merged like any commit on removal.

**Reads and merge.** An aspect reads the join of its durable and its ephemeral state (spec/crdt.md §4.1); normally one side is empty (both: schemas that disagree; the join is defined).

## API
- A `Write` is one commit (notes/api.md Writes), so durable beside ephemeral writes is `Clash` (a peer could see one without the other), and so is a `+` write on a thing created in the same `Write`. `purge` on an ephemeral aspect writes a durable request, so beside an ephemeral write it is `Clash`.
- Undo: ephemeral commits are reverted by their ids like any. An ephemeral aspect is in an undo scope only when named by `Scope::Aspects`, so document undo never steps through cursor moves.
- No node targeting (a value can name a node); a signal for everyone holding a thing goes on that thing.

## Local engine
- `osis-engine` `ephemeral/`: ephemeral writes are memory commits in Core; `Eph` keeps only unsent and delivered relay-only commits. Memory commits are chunked and paged as durable ones; one still past a blob is `Misuse` (nothing of the batch applies). `purge_by(..)` asking other than `writer` is `Misuse`.
- **Two sessions per open** (spec/crdt.md §2.1): `Core::session` for plain writes, `Core::expiring` for expiring ones. Why: an expired or superseded delta's range is forgotten, and under the plain session it would leave a gap no snapshot frontier passes, so nothing later of the session would be covered.
- **Fresh sessions** (spec/sync-compaction.md §2; `Core::fresh_session`, when an own write of the current sessions falls): a write invalid for good stops every snapshot frontier of its session below it, so later writes would be held uncovered at every holder until a restart. Bound: at most one session per write the node makes, however an admin flaps its role.
- Local ephemeral memory is the app's; no cap.

## Undo
- One mechanism with durable undo (notes/api.md Commits): an ephemeral commit is reverted by an ephemeral undo commit whose inverse comes from kept history held in memory. Without a `keep` entry for the aspect no undo there works (`NotUndoable{NotKept}`); with one, bodies stay held to their bound (the cover drop waits for `part_keep`, spec/history.md §3 Kept while live); an ephemeral commit forgotten here is unknown and revert is `Invalid`.
- A copied expiring value is written back under the expiring session; copying back values of different expiries is `Clash` (`undo::copy_expiry`). An undo copies back no expired content.

## Synced ephemeral data
**In osis-sync**: an ephemeral commit is judged, logged, relayed and deleted exactly as a durable body, every sync row about it in the store's memory part (store/memory.rs; notes/sync-store.md), lost at a restart. The blob prefix's class (osis-blob `Class`) lets a node keeping S in a blind store route and cap it without opening it (spec/sync-store.md §6).
- **Ephemeral commit**: header marker `ephemeral` (`EphClass::Plain` or `Relay`), a content commit or snapshot in the form a durable one would use, no records, signed, encrypted and wrapped as any commit.
- **Forgotten headers** (spec/sync-compaction.md §2 Forgetting): a forgotten memory commit's header is kept while its entries are known, so deletes of a commit not held are judged by it. One held again is judged by the join like any held body, never by the record of what covered it when forgotten, or a holder deletes the author's every new logging.
- Only commits the engine verified and holds are kept, served and spread. A replayed old ephemeral commit only re-adds writes its stamps already lose to, or that holders still have.
- **Ephemeral signals** (spec/sync-compaction.md §2 relay-only commits): one relay-only commit per write, never paged, pushed to the unit's other peers and held by none, admitted through `osis_proto::RelayGate`. The gate gives each source an equal share of S's rate, so one flooding source leaves the others theirs. The dedup floor past `MAX_DELIVERED` is per author (a shared floor would let one flooding writer drop everyone's signals); a blob is recorded as seen only once verified, so keyless junk cannot raise the floor.

## Memory commits
Ephemeral data is Core's memory class end to end.
- **Snapshots and covering** (`retention/memory.rs` `drop_covered`): a memory compaction snapshot is commit form, the aspect's whole state at that node, no expiring write. **Covered drop rule**: a body whose author is this node drops as covered only under this node's own snapshots; any other author's body drops under any valid held snapshot covering it, so a lowered compactor's snapshot loses at most the lowered author's own writes (why: What follows from memory, Own bodies under own covers). No receipts for memory commits.
- **Trigger**: the one compaction trigger for durable and ephemeral aspects (notes/engine-retention.md, The compaction trigger), local-only aspects too (else a rewritten UI value keeps every body).
- **Paging and large values** exactly as durable ones. Why paging: valid commits from others can grow an aspect's state past a blob, so no writer check could keep snapshots unpaged. A forgotten commit's freed pieces are deleted at other nodes as a durable drop's.

## Caps and full peers
- **Decode rule** (spec/sync-compaction.md §2 Holding): nothing of a memory commit from others is decoded before every page and value root it links is held (`apply::memory::memory_gate`). Only a commit whose author signed it waits so. A waiting one is examined again by the engine's own wakes, as a durable one.
- **Caps**: only a node keeping S in a blind store caps S's ephemeral entries (notes/sync-store.md Caps); no cap bounds what a reader holds (it forgets as Holders and expiry say). A peer's refusal: the writer retries.
- **Full peer** (spec/sync-compaction.md §2; spec/sync-judgement.md §4 Deletes): at a peer full for the unit, a writer deletes a forgotten commit's entries without waiting for its carrier there, which waits for the room they hold; else the peer keeps entries every holder forgot, and one with room for one refresh of a cursor and not two keeps the old one to its expiry. At most once per peer: a holder lacking the carrier logs it again, and deleting again would loop. Rejected: the full peer giving room that grew to what it refused before anything new (a carrier larger than the room freed is refused again and the loop goes on).

### Bounds
(notes/arbitrary-values.md; the trigger's `FACTOR` and `ENTRY_CHARGE` are in notes/arbitrary-values-table.md)

| value | class | at 0 / at infinity |
|---|---|---|
| delivered relay-only IDs (`MAX_DELIVERED` 2^16) and received relay blobs (`MAX_RELAY_SEEN` 2^16 node-wide) | resource bound: past the count the earliest is forgotten and its `ts` becomes a floor (per author for delivered IDs, per unit for blobs) at or below which relays are dropped: never delivered twice, a flood drops late signals | no dedup / unbounded memory from a hostile writer |
| `MAX_RELAY_BLOB` 64 KiB (spec/wire.md §2) | resource bound: larger relay-only blobs refused, not sent | no signals / 8 MiB pushed per entry per subscriber |
| relay rate per unit: `RelayLimits` 6000 and 32 MiB per minute | resource bound: code 4 | no signals / traffic at line rate times subscribers |
| ephemeral tombstone lifetime: `MAX_DRIFT` (spec/wire.md §2) | minor consequence: past it a holder that missed the deletion may log the entry again; the next writer finding it covered deletes it again | logs again at once / memory per delete for 30 days |
| memory commits known with no body, for a part dropped while invalid (`retention::kept_invalid`): no number of their own | kept until node-sync knows no entry of it or a restart; bounded by what peers list (issues/resource-limits.md) | - |
| memory commits held only as purged leftovers (`retention::kept_purged`): no number of their own | kept while an entry is known or a delete of one is within `MAX_DRIFT`, then forgotten | leftovers outlive any fall's use / memory grows by every purged write until restart |

## Restarts and lost access
- **Restart**: everything ephemeral is gone locally and the next open draws new sessions. Syncing brings back what holders kept, own old-session writes included. A peer's restart loses its entries; holders log them again, since presence is per connection.
- **Lost read access**: forgetting what a node lost (notes/engine-lost-access.md Forgetting) takes the memory class too.
- **Open**: a node that stops syncing a unit while it still reads the things keeps their ephemeral state until restart.

## Convergence
Ordinary (spec/sync-judgement.md §3): a holder bridging two peers carries ephemeral state across; a joiner or restarted node gets it from any peer holding it.
- **A snapshot turning invalid** (spec/sync-compaction.md §2): what it covered is missing again, but a memory commit forgotten under it left no record, so the entries it forgot are opened again and every stream lists its memory entries again. For those a peer deleted, a writer still holding a valid part writes a fresh snapshot: logging the covered entries again would meet the peer's tombstone.
- Limits (as durable's, spec/validity.md §2.7):
  - A write covered by a snapshot that fell comes back only from a node still holding it; one no node holds stays gone until its author writes the aspect again.
  - What a node wrote under the old session after the grant's key and before it learned of its lowering stays held uncovered, within the caps, until it restarts.
  - Relay-only: within `MAX_DRIFT` of its `ts` a signal can arrive late, and a restarted node can see one again if a replayer sends it to a peer that forgot it.
  - Relays are not delayed, so every bridging holder logs a duplicate.

## Expiry
- Expiry is death by timer (spec/crdt.md §4.8): the values die at T and the body follows, whatever the deltas' keep bounds. "Keep at least until T" is a retention bound (spec/history.md §4), a different thing.
- Core expiry is the hard upper bound every store enforces unattended (disappearing messages: read-based timers are app writes). A node keeping S in a blind store learns which entries expire and when (notes/sync-unread.md). Not provided: minimum retention enforced at a node keeping S in a blind store (legal hold): it deletes whatever a current writer's Delete tells it to.
- **Ephemeral expiry is durable expiry** (spec/crdt.md §4.7): at T every write of an ephemeral delta is gone, the body drops and its commit is forgotten; a node that missed the delta reads the same. Nothing is held per expired commit, element or entry (`scale::expired_list_elements_hold_near_nothing`).
- **Expiry never waits for a Tick** (durable too): a Tick comes late (a throttled wake, a suspended process), so the osis handle runs `expire_due` before every call and every sync step. Pushed change events still wait for the Tick or the next call. Tests reading through the engine call `expire_due` first.
- Nothing is kept "until every receiver has seen it": the receiver set is open and nodes die. What must survive every holder forgetting it is durable state: state the receiver owns and clears, or a list with expiry.

## Values that live while their author is there
A value that should live only while its author is there (a cursor, an "online" mark) is an ephemeral aspect with a short default expiry whose author rewrites it before it expires; when the author's node goes away the rewrites stop and the value is gone at every holder by its last write's expiry. Nobody needs to notice the departure: no connection tie at peers, no source tracking or un-merge at holders, no lease constant.
- **Helper**: `keep_alive(&value) -> KeepAlive` writes the value and rewrites it every half of the key's default expiry until dropped. A rewrite is an `overwrite` (`Op::Replace`): a `set` of an equal value writes nothing, so the value would expire.
- **Cost**: at a map key each rewrite supersedes the one before it (Superseded expiring writes; `scale::overwrites_of_a_key_hold_their_last`), so a holder holds about one commit per kept value; at the aspect's root the rewrite carries a reset and sheds nothing (issues/keep-alive-never-sheds.md).
- Two nodes keeping one path alive overwrite each other: key by node, not account. The schema's expiry trades how long a departed author's value lingers against rewrite traffic.
- Rejected: write-level "until the author disconnects". It needs a tie per connection, holders tracking which peer still has the author's entry, un-merge when none does and a lease backstop for half-open connections, and "disconnected" is per path, so holders behind different peers disagree.

## Superseded expiring writes
The one rule beyond the durable ones and memory's (spec/sync-compaction.md §2 superseded parts): a drop that is neither cover, expiry nor purge. A rewrite at a map key is `Op::Put`, a fresh entry beside the old one, which stays live in the CRDT (shadowed only in the read) until its expiry, so the old write is not dead and every snapshot carries it. Without this rule a renewed value costs one commit and entry at every holder per rewrite until each expires (a cursor per author filling a peer's default cap). Rejected: a move as removal plus `Put` (a map tombstone per move in every holder's state); expiring covers (they bound the bodies but not the state, which still holds one entry per rewrite until each expires, and each is a whole-aspect commit where this rule costs nothing on the wire). Built for memory only: a durable expiring value rewritten often stores one body per rewrite until expiry. Alternatives: issues/connection-lived-data.md.
- Judged per part by the two parts alone (`retention/memory.rs` `supersedes`, its fragment share `osis_crdt::Fragment::supersedes`, modelled by crdt-model's `supersede`: `superseded_parts_change_no_read` drops in random arrival orders and reads as the full join; `tests_model::supersedes_as_the_models` holds the crdt to it), since a commit-level rule would make the author and holders differ through the covered drop rule's own-author exception. A received commit all of whose parts are superseded on arrival is not held.
- One shape: an edit into an element or entry another commit made beats the edit before (the edit writes into a record it does not create, which the read alone cannot see, so such writes must be dead, §4.8). So an element of a list or map edited again and again holds its making and its last edit (`scale::edited_ephemeral_elements_hold_their_last_edit`).
- **A part making a record is never superseded** (a map entry, set, bag or sequence element), even where a later fresh `Put` reads over it: the record is addressed by its dot, so dropped it takes with it what others write into it, and a removal of the key written where it was dropped leaves it live in the full join (crdt-model `superseded_parts_change_no_read` finds both under `Supersede::Records`, the second with no other writer). So a value rewritten by fresh `Put`s holds one entry per rewrite until each expires; rewrite into the entry instead.
- **Found by place**: a superseder writes at every place the superseded part writes (spec/sync-compaction.md §2), so `Indexes::supersedable` files each expiring part under its least place and a new part looks up its own places: work per write is what the author holds at the places it writes, not on the aspect (`scale::superseding_judges_the_places_written`). Judging a part against later held ones (out-of-order arrival, an expiry's leftover) walks the aspect's commits stamped after it.
- **Not death, but convergent** (spec/crdt.md §4.8): the drop is a function of the commits held, never of later writes. A superseded part's commit is forgotten as soon as nothing of it is held, so memory follows live writes, not edits (`scale::edited_ephemeral_elements_hold_their_last_edit`). The drop stands until a held part on its aspect falls here (turns invalid or is purged, `memory::fell`): a commit still held for another part gets the part fetched again, and node-sync asks each stream carrying the thing for its live ephemeral entries again (`Streams::ephemeral_again`), so a forgotten one comes back from any holder and is judged again (`validity::a_superseder_turning_invalid_brings_back_what_it_superseded`, `a_superseder_purged_brings_back_a_part_of_a_commit_still_held`, osis-sync `streams::a_superseder_falling_asks_again_for_what_it_superseded`; crdt-model `superseded_parts_change_no_read`, whose `NoAsk` control fails). Only a held part's fall asks: superseding is transitive (the conditions below), so a dropped superseder's own superseder supersedes what it did, and a superseder dropped as covered is dead under its coverer's writes, which kill what it superseded too. A node that removes the author held every valid part it lists, so a valid superseded part has a holder or a valid superseder there. Its entries are not deleted at blind stores: they stay to their expiry (issues/superseded-entries-at-blind-stores.md). Each condition closes an order dependence or a read change:
  - neither part carries any reset: a superseder with a reset makes the relation intransitive (q replaces the aspect over p, r later puts without it: r supersedes q but not p, so p is dropped or held by arrival order), and a superseded part with a reset takes its tombstones with it at holders but not at the author;
  - the superseder expires, so no cover ever absorbs it (a node that got only the cover would read the move again once the plain entry is removed);
  - the ts order and the expiry guard: a later write expiring sooner, or an older write with an equal value, supersedes nothing.
- Rejected: real death. Each move would have to tombstone every own unexpired entry of the key, since dropping a commit drops its tombstones too.
- An own commit superseded before it was sent is forgotten, never sent: a burst of moves before one pull goes up as the last one.

## The all-nodes predicate
"All nodes a thing syncs to" is a state predicate computable at nodes that read the unit, never a protocol condition: per unit, the nodes with an entry in the thing's `dial.0` written along a valid path (not "every node of every holder", which needs rosters readers never see).
- No shared data says when another node last synced; a recency predicate needs a new source (a peer's word over a connection).
- Uses: write a new schema form once every node reads it, clean up a receiver's list once every own node has acked. "Buffer until all have seen it" = state the receiver owns plus this predicate plus expiry as backstop: a core helper later, not sync machinery.
