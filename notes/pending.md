# Pending: how long a node keeps what it cannot judge
> Summary: The one rule for a pending commit's lifecycle (kept exactly while a grounded carrier would bring it again, whatever it awaits), the reasons a commit pends, the mechanisms that build the rule today and where they diverge from it (parked kept for good), the model (core/test/tla/converge/Unjudged.tla), and what is left to build.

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
- **Carrier rows** (`apply::carriers`, rows `pc/`): `Entry`, `Report`, `Own`, the memory lane, each carrying every part of its commit but one outside the node closure (below); a verdict per commit forgets an uncarried durable copy at the end of the transaction, and its uncarried waiting parts once the grace is over.
- **Entry carrier** (`store::follow` `Carriers::entries`): a sync verdict per entry-carried commit over its blobs (`Engine::commit_blobs`), their naming in the store and their showing by a whole-serving source (`Store::shown_whole`), so the carrier goes with the last of them whatever order they go in. A source's rows serve whole unless they stand still on a connection up (the `STILL` connection rows, in memory: told outdated, or the member left, until it joins served whole); a restart reads rows as whole until the stance is told again.
- **Showings followed** (`Carriers::unnamed_rows`, an `Effects` per blob no entry names, with a start sweep of entry-carried commits): a showing is a carrier, and the blob rows of a carried copy stay, so the want reads them known.
- **The grace** (`Read::unjudged`, `Engine::pends_unjudged`, `Engine::pend_passes_ended`, spec/sync-judgement.md §1 Unjudged blobs): an own entry of a commit pending whole, not parked, leaves with no tombstone once the passes in flight as the commit came to pend end (the needed table's flights, spec/history.md §12 Judged at the end of the pass), still pending. It saves fetching the blob again when what the commit awaits comes in those passes: once the entry left, the blob's seal and bytes are gone (`Engine::unnamed_blob`), so the commit applying later fetches it again to log it. Bounded: a complete pass ends by `PASS_WAIT_MS`, a delivery by the stall rule, a hand pass as its call returns. Memory only: after a restart it runs from the open, so it ends at sync's first statement of passes (the pass under way at the stop begins again at a later place): a restart shortens it, which costs a fetch at most.
- **Outside the node closure** (`Carried::Outside`, spec/commits.md §4 Outside the node closure): a part awaiting the entry of a thing the node closure does not hold (a thing kept in it in a blind store, a fork pending among them, keeps its units synced) whose minting the node holds has no carrier, whatever carries its commit, and goes by the carriers verdict once the grace is over (`carriers::pend_over`, restarted by `waits::grace_from_now` as the part comes to wait or the first minting held arrives; another minting changes no carrier, `another_minting_restarts_no_grace`). The blob stays for the commit's other parts (held, or pending carried): it is the memo, so the part is not fetched again until the thing enters and its unit, pulled anew, brings it (`UJ_part_*`).
- **Records learned only while awaited** (`Engine::record_awaited`, `Root::Awaited`): the same rule from the other side; a record blob's other records pend with its entry as carrier.
- **The quiet check** (`Engine::pends_at_quiet`, the osis world's and the osis-sync harness's one oracle of pending): at quiet a node pends only on a local input not in hand (`Drift`, `Fault`, `Parked`, `Outside`, an excluded `Epoch`), carried.
- **Pending again** (`atomic::pend_again`): a held commit turned unjudgeable is forgotten and its entries opened again, so it pends carried by them.

## Where code or spec diverge
- **Parked is kept until it can be judged.** An entry of a commit not held is not judged (`read/ground.rs`), and `pends_unjudged` leaves parked commits out of the grace, so a parked entry stands in the own store, shown to other readers, until an upgrade. A writer's withdrawn parked commit stays at every reader of an older build for good, each showing it to the others (`UJC_keep_local`). spec/versioning.md §2 asks a node to store and relay what it cannot read; the rule says relay it while a ground source stands by it. Question for Tess: issues/parked-kept-for-good.md.

## Model
core/test/tla/converge/Unjudged.tla (README there): `Kind` "src" (what e awaits is served by sources) or "local" (a local input, fair or maybe never), `Out` (a removed reader, whole again), `Restarts` (the told stance lost until a connection tells it again), `Hostile` (a source never withdrawing, showing e, or e and what it awaits). Properties: `Agree` (a reader whose input is in hand holds e exactly while the logger needs it), `Grounded` (in the end a reader keeps e unjudged only while the logger or the hostile source shows it), `Quiet` (no storm).
- A grace of a complete pass, the copy kept by a whole-serving source's showing, holds all three in every combination swept: both kinds, fair or not, `Out` none, once and back, `Hostile` none, e and eR, a restart (`UJ_built_src`, `UJ_built_local`).
- An entry dropped at any time holds too (`UJ_now_*`), so the grace is cost alone; the built one (the passes in flight) drops within that.
- Kept until judged fails `Grounded` with a local input that never comes (`UJC_keep_local`: parked today); with a source-served input it fails `Agree` (`UJC_keep`).
- A copy kept only where the showing source also shows what it awaits fails `Quiet` (`UJC_supply_local`).
- Parts carried separately (`Part` "also": a part on a thing outside the closure whose minting the reader holds has no carrier, dropped at any time while it waits, the thing entering maybe never) hold all three over every `Rule` (pass, now), `Kind`, `LocalFair`, entering fair or not, `Out` none or back, `Hostile` none, e, eR, a restart (`UJ_part_*`, swept by hand: 88 combinations).
- A blob whose every part the reader holds lies outside its closure (`Part` "only") fails `Quiet` (`UJC_part_only`): nothing keeps its blob, so it is fetched and dropped for good while the thing stays out.
- Not modelled: several commits, stores, reports.

## Left to build
- Parked follows the rule, once Tess agrees: `pends_unjudged` becomes "pends whole", the grace and the showing carrier apply to parked commits, spec/versioning.md §2 and spec/sync-judgement.md §1 say relay while shown. Deletes the parked carve-out in `pends_unjudged` and `read/ground.rs`.

## Premise of `UJC_part_only`
`UJC_part_only` holds only where no unit the node syncs shows a blob whose every part it holds lies outside its closure with the minting held. The units a node syncs hold things of its closure, but for a thing followed outside it (a link's K and target, a locator's target), read once a read secret of it is held for its role (`Engine::thing_holdings`; a reading-only one keeps it a stub, `a_followed_thing_is_read_only_by_secrets_held_for_a_role`). That secret comes with the role the redeem acts on in the same step: a link's join writes the strongs (spec/links.md §2 Redeem), a locator reaching its target writes one (§5). So the thing enters within the passes in flight and the grace keeps its content meanwhile. Checked by reading, not by a probe.
