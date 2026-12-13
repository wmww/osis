# Pending: how long a node keeps what it cannot judge
> Summary: The one rule for a pending commit's lifecycle (kept exactly while a grounded carrier would bring it again, whatever it awaits), the reasons a commit pends, the mechanisms that build the rule today and where they diverge from it (parked kept for good, two quiet oracles, a second grace and a second drop path), the model (core/test/tla/converge/Unjudged.tla), and a build plan.

## The rule
A pending copy (a commit pending whole, or the waiting parts of a held one) is a cache of what its carriers would bring again.
- It is kept exactly while a **carrier** stands: something that, were the copy dropped now, would bring the commit (that part) back. With none, it counts as never received: no tombstone, no memo. The next carrier brings it again.
- The carriers: the node's own write; the memory lane; an entry in its own store; a showing by a source the node would fetch it from (one serving the unit whole: an outdated member's rows only grow and it serves nothing of them); a current holder's stranded report.
- **Grounded**: support rests on someone's judgement that the commit belongs: a writer standing by its entry, a store keeping what writers stamped, a holder's report, the node's own must-hold verdict on a held commit. A node's holding of what it cannot judge grounds nothing: its own-store entry of such a commit stands only for a grace, and its copy is never shown. Without that, two readers each show the other what neither can judge, for good.
- **What it awaits does not matter**. Served by sources or local (below), the copy stays while carried and applies when the input arrives. Keeping it only where a showing source could also supply the input fails: a local input has no supplier, so the copy is dropped and fetched again for good (`UJC_supply_local`).

Why exactly this: dropping a copy a carrier still offers makes the want fetch it again (a storm, or a memo to stop it, which is the copy without the bytes); keeping one nothing offers keeps it for good, as nothing will ever say to drop it.

A hostile source keeps a reader's copy as long as it shows the entry: its choice, inside its bounds (issues/resource-limits.md). Dropping instead would only make it fetched again from the same source.

## What a commit awaits
spec/commits.md §4 Pending; the engine's `Reason` and `pend::Await`.

| reason | input | who brings it |
|---|---|---|
| `MissingChain`, `UnknownCreated` | a record, a grant write on the stated path | sources (record blobs, copies, role entries of the unit) |
| `Epoch` (a part) | the rotation taking the epoch in | sources; never, for an epoch made on the other side of a fork |
| `WaitBlobs` | a page or a linked list blob | sources |
| `Drift` | the clock reaching `ts` less `MAX_DRIFT` | local, always comes |
| `Outside` (`Await::Enters`) | the thing entering the node closure | local; its arrival brings the thing's unit, a new carrier |
| `Parked`, `Fault` | an open, an upgrade | local, may never come |
| `Unexamined` | the first examination after an open | local, transient |

An expiry passed drops the copy's parts whatever carries them (spec/history.md §9).

## Mechanisms today
Each builds a part of the rule.
- **Carrier rows** (`apply::carriers`, rows `pc/`): `Entry`, `Report`, `Own`, the memory lane; a verdict per commit forgets an uncarried durable copy at the end of the transaction.
- **Entry carrier released** by sync (`store::follow::release`) when no entry names a blob of the commit and no whole-serving source shows one (`Store::shown_whole`; the `OUTDATED` connection rows, in memory, so a restart reads rows as whole until the stance is told again).
- **Showings followed** (`Carriers::unnamed_rows`, an `Effects` per blob no entry names, with a start sweep of entry-carried commits): a showing is a carrier, and the blob rows of a carried copy stay, so the want reads them known.
- **The grace** (`Read::unjudged`, `Engine::pends_unjudged`, spec/sync-judgement.md §1 Unjudged blobs): an own entry of a commit pending whole, not parked, leaves with no tombstone once a complete pass of S begun after it came ends still pending.
- **Outside the node closure** (`retention::needed::uncarried`, spec/commits.md §4 Outside the node closure): a part awaiting its thing's entry goes once the passes in flight as it came end, whatever carries it. The held commit is the memo: its blob is known, so it is not fetched again until the thing enters and its unit brings the part (`UJ_ground_local`).
- **Records learned only while awaited** (`Engine::record_awaited`, `Root::Awaited`): the same rule from the other side; a record blob's other records pend with its entry as carrier.
- **Pending again** (`atomic::pend_again`): a held commit turned unjudgeable is forgotten and its entries opened again, so it pends carried by them.

## Where code or spec diverge
- **Parked is kept until it can be judged.** An entry of a commit not held is not judged (`read/ground.rs`), and `pends_unjudged` leaves parked commits out of the grace, so a parked entry stands in the own store, shown to other readers, until an upgrade. A writer's withdrawn parked commit stays at every reader of an older build for good, each showing it to the others (`UJC_keep_local`). spec/versioning.md §2 asks a node to store and relay what it cannot read; the rule says relay it while a ground source stands by it. Question for Tess: issues/parked-kept-for-good.md.
- **Two quiet oracles, two lists.** osis `world/check.rs` `nothing_pends` allows `Drift`, `Outside`, and an `Epoch` made on the other side of a fork; osis-sync `harness/quiet.rs` counts as reached `Drift`, `Fault`, and `Parked` or `Epoch` with an entry. By the rule, a node at quiet pends exactly the commits whose input is local and not in hand (`Drift`, `Fault`, `Parked`, `Outside`, an excluded `Epoch`), each carried by a ground carrier.
- **Two graces.** The unjudged entry waits for a complete pass of S begun after it came; the outside part waits for the passes in flight as it came (spec/history.md §12 Judged at the end of the pass). The model shows the grace is cost alone (`UJ_now_*`: no grace converges too): it saves fetching the blob again when what it awaits comes in the same pass. One grace serves both.
- **The entry carrier released by event**: issues/entry-carrier-unreleased.md (a blob whose row went first maps to no commit).
- **Carriers are per commit**, so `uncarried` is a second drop path for outside parts beside the carriers verdict.

## Model
core/test/tla/converge/Unjudged.tla (README there): `Kind` "src" (what e awaits is served by sources) or "local" (a local input, fair or maybe never), `Out` (a removed reader, whole again), `Restarts` (the told stance lost until a connection tells it again), `Hostile` (a source never withdrawing, showing e, or e and what it awaits). Properties: `Agree` (a reader whose input is in hand holds e exactly while the logger needs it), `Grounded` (in the end a reader keeps e unjudged only while the logger or the hostile source shows it), `Quiet` (no storm).
- The built rule (grace a pass, copy kept by a whole-serving source's showing) holds all three in every combination swept: both kinds, fair or not, `Out` none, once and back, `Hostile` none, e and eR, a restart (`UJ_built_src`, `UJ_built_local`).
- No grace holds too (`UJ_now_*`).
- Kept until judged fails `Grounded` with a local input that never comes (`UJC_keep_local`: parked today); with a source-served input it fails `Agree` (`UJC_keep`).
- A copy kept only where the showing source also shows what it awaits fails `Quiet` (`UJC_supply_local`).
- Not modelled: parts of a held commit (the outside part is modelled as a memo by `Memo` "ground"), several commits, stores, reports.

## Build plan
Not built. In order; each lands alone.
1. One oracle: a shared predicate in osis-engine test support (pending at quiet only on a local input not in hand, and carried), used by both quiet checks. Tests only; expect it to find what the two lists hid.
2. Parked follows the rule, once Tess agrees: `pends_unjudged` becomes "pends whole", the grace and the showing carrier apply to parked commits, spec/versioning.md §2 and spec/sync-judgement.md §1 say relay while shown. Deletes the parked carve-out in `pends_unjudged`, `read/ground.rs` and the oracles.
3. The entry carrier as a verdict over what the store names (issues/entry-carrier-unreleased.md's direction), deleting the release-by-event path in `Carriers::settle` and the start sweep's `entry_carried_all` loop.
4. One grace: the unjudged entry leaves once the passes in flight as it came end (the needed table's `flights`), deleting `Read::unjudged_since`, the `Unjudged` verdict's pass places and its `wait_pass`; spec/sync-judgement.md §1 cites spec/history.md §12. Check first: a first sync of S then fetches again a body whose record came later in a pass begun after it (count in a scale test).
5. Carriers per part, so a part on a thing outside the node closure has none and goes by the carriers verdict, deleting `needed::uncarried` and its `excess` branch. Check first that no unit the node syncs shows a blob whose every part lies outside its closure (else that commit, pending whole, is fetched again each pass); model parts before building.
