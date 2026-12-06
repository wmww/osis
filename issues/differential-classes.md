# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`, oracle held-model `addresses::closure`) finds a node diverging from the model or the reference: reads unlike the reference, a thing's own units held unlike the model, store entries under a thing not held, a thing kept unread behind its readers' head, a caught-up reader lacking a must-hold body, a storm at full size, writes gone alike under a cover that turned invalid, an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

Seen with the oracle on the current design (every thing under its own address); full size is 100 seeds, 12 failing.

| Class | Seeds failing |
|---|---|
| A node reads a thing unlike the reference | full size 9, 65, 81, 83 |
| A thing's own units held unlike the model | full size 63 (none, model stub) |
| Store entries under a thing the node does not hold | full size 3, 66 |
| A thing kept unread behind its readers' head | small 3 (tools/known_failures.txt); full size 23, 48, 85 |
| A caught-up reader lacks a must-hold body at quiet | full size 13 |
| A storm past the delivery cap | full size 52 |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| An engine Corrupt at the end of a history | none now |

## The oracle's stub routes untested at small size
The stub routes of the oracle (reached things, holder stubs, the public through holders) decide nothing at small size: 12 small seeds fail alike with each taken away (`addresses::Rule` controls in `Model::view`), and the default tests pass without them. Histories reaching them want grants to things and no-role strongs to things whose record the node holds; held-model's own hand worlds are their controls meanwhile.

## Reads unlike the reference, own units unlike the model, entries under a thing not held
Causes found and fixed in the reads class: a derived epoch's sibling at a fork of the mint admin never covering (the hang), an ask not answered when the public came to hold a role, a paired node's locator peers dropped before it held the account's `dial.0`. Seed 9 shrank (22 steps, budget spent) to a pairing with grants to the paired node's account and a store fault (`Disk(4, 18, Fail)`); not traced. The others are not shrunk. The old oracle checked holdings and entries for things it called independent only, so the last two classes may be old product behaviour seen for the first time. Start from a shrunk script (`OSIS_SYNC_SHRINK=1`) and the model's view in the printed check (`at_check`: per account its records and located targets).

## A thing kept unread behind its readers' head
Node 0 keeps thing 0 unread at a head its readers have moved past. Not shrunk. A full-size seed once showed the shape: node 1's account given sync on thing 0, removed, given read, removed and given sync again; node 1 kept thing 0 unread by the last grant's claim alone (the older claims' epochs not covering the removal) and stayed at that head while the readers' head moved on.

## A caught-up reader lacks a must-hold body at quiet
"must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 2, ..)]". Not shrunk, not diagnosed.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
