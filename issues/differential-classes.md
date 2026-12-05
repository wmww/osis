# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`) finds a node diverging from held-model or the reference: a stub the model does not follow (full-size seed 18), a thing kept unread behind its readers' head, a caught-up reader lacking a must-hold body, writes gone alike under a cover that turned invalid (no oracle excuse), an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

| Class | Seeds failing on main |
|---|---|
| A stub the model does not follow | full size 18 |
| A thing kept unread behind its readers' head | small `881276323559`, 3 (tools/known_failures.txt) |
| A caught-up reader lacks a must-hold body at quiet | small `684376802703` (tools/known_failures.txt) |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| An engine Corrupt at the end of a history | none now |
| A node reads a thing the model does not | small seed 1 (cause unchecked; seen once the harness mints only with actors: `NewIn` waits for an admin's `Rotate`) |

## A stub the model does not follow (full size 18)
"node 0's sync set holds thing 4 as Some(Stub), the model None". Node 0 holds thing 4 (minted by node 2 in a thing node 0's account reads by a grant; the public reads it too) as a stub alone, its node closure no reader of it; the model has it neither held nor followed. Not the sync-set rule for things the node closure reads (fails alike with it undone). Undiagnosed: start from which of held-model's stub routes (`View::followed`: opened keys, a held signal, a unit's reference or chain) should name thing 4, and which node rule brought it.

## A thing kept unread behind its readers' head
"node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep". Not shrunk. A full-size seed once showed the shape: node 1's account given sync on thing 0, removed, given read, removed and given sync again; node 1 kept thing 0 unread by the last grant's claim alone (the older claims' epochs not covering the removal) and stayed at that step while the readers' head moved two steps on.

## A caught-up reader lacks a must-hold body at quiet
"must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 2, ..)]". Not shrunk, not diagnosed.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
