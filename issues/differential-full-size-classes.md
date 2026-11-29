# Sync differential: failure classes beyond the gate's seeds
> Summary: the sync differential: 1 of 100 full-size seeds fails (18: a stub in a node's sync set the model does not follow, undiagnosed); at small size a thing kept unread behind its readers' head and a caught-up reader lacking a must-hold body; an engine Corrupt last reached at an older tree; the reads-unlike-reference class is issues/differential-reads-unlike-reference.md.
> Priority: normal
> Tags: sync, engine, tests

Seeds move whenever commit bytes or delivery order change: work from the scripts, and turn each class into a hand-written test (notes/principles.md, Never pin a seed). Replay a seed: `OSIS_FULL=1 OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain`; the 100 run in two `tools/heavy` holds of 50 (`OSIS_SYNC_START=0`/`50`, `OSIS_SYNC_SEEDS=50`; about 120 s wall each). A failing check prints the history as a script; `OSIS_SYNC_SHRINK=1` shrinks it, in a hold, from a copied test binary (edits to the tree then do not rebuild under it); at small size a shrink takes minutes and also says whether the shrunk script fails on seed 0's world (then it is a hand test as it stands). A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`: full size is 3 accounts over 4 nodes). Each seed below fails on main.

| Class | Seeds |
|---|---|
| A node's sync set holds a stub the model does not follow | full size 18 ("node 0's sync set holds thing 4 as Some(Stub), the model None") |
| A node keeps a thing unread at a step behind its readers' head | small size `OSIS_SYNC_START=881276323559` ("node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep") |
| A caught-up reader lacks a must-hold body at quiet | small size `OSIS_SYNC_START=684376802703` |
| A node reads a thing unlike the reference | small size 229264942808: issues/differential-reads-unlike-reference.md |

## A node's sync set holds a stub the model does not follow (18)
Node 0 holds thing 4 (minted by node 2 in a thing node 0's account reads by a grant, so node 0 has read on it through the record grant; the public reads it too) as a stub alone, its node closure no reader of it; the model has it neither held nor followed. It fails alike with the sync-set rule for things the node closure reads undone, so it is not that rule. Not shrunk, not diagnosed: start from which of held-model's stub routes (`View::followed`: opened keys, a held signal, a unit's reference or chain) should name thing 4 and which rule of the node's brought it.

## A node keeps a thing unread at a step behind its readers' head
Small size `OSIS_SYNC_START=881276323559`. Not shrunk, not diagnosed. A full-size seed reached it once (node 1's account given sync on thing 0, removed, given read, removed and given sync again; node 1 kept thing 0 unread by the last grant's claim alone, the older claims' epochs not covering the removal, and stayed at that step while the readers' head moved two steps on).

## A caught-up reader lacks a must-hold body at quiet
Small size `OSIS_SYNC_START=684376802703` ("must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 2, ..)]"). Not shrunk, not diagnosed.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the engine's end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No seed of the 100 reaches it now. Its last failing history (full-size seed 9 at 78d1462a33, store faults on three nodes: `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script, so it is either fixed by a later change or no longer reached that way: an engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
