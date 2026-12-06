# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`, oracle held-model `addresses::closure`) finds a node diverging from the model or the reference, all at full size: store entries under a thing not held, a caught-up reader lacking a must-hold body, a storm, writes gone alike under a cover that turned invalid, an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

Seen with the oracle on the current design (every thing under its own address); full size is 100 seeds, 3 failing; small size passes.

| Class | Seeds failing |
|---|---|
| Store entries under a thing the node does not hold | full size 66 |
| A caught-up reader lacks a must-hold body at quiet | full size 13 |
| A storm past the delivery cap | full size 52 |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| An engine Corrupt at the end of a history | none now |

## The oracle's stub routes untested at small size
The stub routes of the oracle (reached things, holder stubs, the public through holders) decide nothing at small size: 12 small seeds fail alike with each taken away (`addresses::Rule` controls in `Model::view`), and the default tests pass without them. Histories reaching them want grants to things and no-role strongs to things whose record the node holds; held-model's own hand worlds are their controls meanwhile.

## Store entries under a thing not held
Seed 66, shrunk (fails on seed 0's world): `[New(1), New(3), Run, Give(0, 1, Holder::Node(2), Syncs), New(3), Give(3, 1, Holder::Public, Syncs), Pair(3), New(0), Rotate(0, 3), Run, Give(4, 3, Holder::Node(2), Syncs), Strong(2, None, 1), Give(3, 1, Holder::Thing(3), Syncs), Strong(2, None, 3)]`: "node 2 keeps 13 store entries under thing 3's unit, which it does not hold" (25 entries on current main, the script still failing). Not diagnosed.

## A caught-up reader lacks a must-hold body at quiet
Seed 13, shrunk (passes on seed 0's world, so replay at seed 13: `differential::holds(13, ..)`): `[New(0), Give(0, 0, Holder::Node(2), Syncs), Pair(0), Run, Unpair(0, 3)]`. "must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 4, ..)]"; on current main the script fails as (holder 4, reader 0): two role commits on thing 0 (its keys.0 and secrets.0, a rotation) node 4 wrote after the Unpair are never streamed to node 0, though the two share thing 0's thing unit. Not diagnosed further.

## A storm past the delivery cap
Seed 52: node 3 steps most, one connection still taking a 5.8 MB transfer at the cap. The shrink makes no progress (each candidate runs to the cap). Not diagnosed.

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send, as a Wants or Found was before its answer counted: none found. The opens' pushes (Digest, Members, Units, HeadMoved, Lost) move only per-connection state or rest on the next digest (spec/sync-opens.md §3 Agreement); stream positions move on the peer's Applied, so a Stream lost with its connection is served again; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again, as spec/sync-streams.md §4 Refused says.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
