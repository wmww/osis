# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`, oracle held-model `addresses::closure`) finds a node diverging from the model or the reference, all at full size: a wanted thing found at a node keeping it unread (a spec call), store entries under a thing not held, a sync epoch a node keeping unread never establishes, a caught-up reader lacking a must-hold body, a storm, writes gone alike under a cover that turned invalid, an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

Seen with the oracle on the current design (every thing under its own address); full size is 100 seeds, 5 failing; small size passes.

| Class | Seeds failing |
|---|---|
| A thing's own units held unlike the model | full size 23 |
| Store entries under a thing the node does not hold | full size 66 |
| A thing kept unread behind its readers' head | full size 85 |
| A caught-up reader lacks a must-hold body at quiet | full size 13 |
| A storm past the delivery cap | full size 52 |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| An engine Corrupt at the end of a history | none now |

## The oracle's stub routes untested at small size
The stub routes of the oracle (reached things, holder stubs, the public through holders) decide nothing at small size: 12 small seeds fail alike with each taken away (`addresses::Rule` controls in `Model::view`), and the default tests pass without them. Histories reaching them want grants to things and no-role strongs to things whose record the node holds; held-model's own hand worlds are their controls meanwhile.

## Own units unlike the model: a wanted thing found at a node keeping it unread
Seed 23, shrunk (fails on seed 0's world at full size): `[New(3), Run, Give(0, 0, Holder::Public, Reads), Run, Pair(2), Lower(3, 0, Holder::Public, Syncs), Run, Strong(4, None, 0)]`. "node 4's sync set holds thing 0 as Some(Stub), the model Some(Unread)" (harness/history.rs:1335). Cause checked: node 4, paired to node 2's account, reaches only node 2, which keeps thing 0 unread (its kept unit, no thing unit). Node 4 wants thing 0; node 2 answers Found (the public holds sync), node 4 follows thing 0 and asks its Head, and nothing more: node 2 syncs no thing unit of thing 0 to share in the stub class, so node 4 never gets the record. spec/sync-opens.md §4 Wanted has only a peer syncing the thing unit answer; the model (`addresses`) lets a keeper share the wanted thing as a stub. One of the two is wrong: either a node keeping T unread answers no Found (and node 4 waits for a reader it may never reach, the same account then holding T apart for good), or a keeper shares T's role entries with a stub asker. Decision (Binnacle, no model question): the model is right. A keeper holds and judges T's role entries (they open under sync secrets), so it serves T's thing unit in the stub class to an asker it judges entitled; waiting for a reader would wait on a designated node.

## Store entries under a thing not held
Seed 66, shrunk (fails on seed 0's world): `[New(1), New(3), Run, Give(0, 1, Holder::Node(2), Syncs), New(3), Give(3, 1, Holder::Public, Syncs), Pair(3), New(0), Rotate(0, 3), Run, Give(4, 3, Holder::Node(2), Syncs), Strong(2, None, 1), Give(3, 1, Holder::Thing(3), Syncs), Strong(2, None, 3)]`: "node 2 keeps 13 store entries under thing 3's unit, which it does not hold". Not diagnosed.

## A thing kept unread behind its readers' head
Seed 85, shrunk (fails on seed 0's world): `[New(2), Give(2, 0, Holder::Public, Reads), Strong(1, None, 0), Lower(2, 0, Holder::Public, Syncs), Rotate(2, 0)]`. Node 1, lowered to sync with the public, takes the rotation's sync epoch 3 secret but never establishes it: it holds no history entry of epoch 3 (no names, nothing superseded), where node 2 has it established superseding 1 and 2. So its head stays at sync epoch 2. Cause guessed: the history box at the new sync epoch is not opened at a node keeping the thing unread; not traced further.

## A caught-up reader lacks a must-hold body at quiet
Seed 13, shrunk (passes on seed 0's world, so replay at seed 13: `differential::holds(13, ..)`): `[New(0), Give(0, 0, Holder::Node(2), Syncs), Pair(0), Run, Unpair(0, 3)]`. "must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 4, ..)]". Not diagnosed.

## A storm past the delivery cap
Seed 52: node 3 steps most, one connection still taking a 5.8 MB transfer at the cap. The shrink makes no progress (each candidate runs to the cap). Not diagnosed.

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send, as a Wants or Found was before its answer counted: none found. The opens' pushes (Digest, Members, Units, HeadMoved, Lost) move only per-connection state or rest on the next digest (spec/sync-opens.md §3 Agreement); stream positions move on the peer's Applied, so a Stream lost with its connection is served again; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again, as spec/sync-streams.md §4 Refused says.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
