# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`, oracle held-model `addresses::closure`) finds a node diverging from the model or the reference, all at full size: store entries under a thing not held, a caught-up reader lacking a must-hold body, a storm, a paired node with no role on its account, writes gone alike under a cover that turned invalid, an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

Seen with the oracle on the current design (every thing under its own address); full size at fdf3ed5645 fails 12 of 100 seeds (3, 12, 58, 66: a caught-up reader lacks a must-hold body; 11, 15, 63, 69: a paired node with no role; 14, 23: a sync set holding a thing as a stub where the model keeps it unread; 65, 88: a node reads unlike the reference); small size fails at a rate too (`OSIS_SYNC_START=423957906739`: node 0 reads a value the model does not; `OSIS_SYNC_START=390855387599`: node 0's sync set holds thing 0 as none where the model has a stub).

| Class | Seeds failing |
|---|---|
| Store entries under a thing the node does not hold | full size 66 (oracle, guessed) |
| A caught-up reader lacks a must-hold body at quiet | full size 3, 12, 58, 66 at fdf3ed5645; small size, `OSIS_SYNC_START=953623020577`, and seed 3 since the record position's incarnation draw moved the rng stream (the same script passes with that draw fixed) |
| A storm past the delivery cap | full size 52 |
| A node reads a thing unlike the reference | full size 65, 88; and 4 of 7 seeds drawing a backup and a restore among the faults (tried once, not drawn: `World::backup`, `World::restore`) |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| A paired node holding no role on its account | small size, `OSIS_SYNC_START=11232036507` |
| An engine Corrupt at the end of a history | none now |

## The oracle's stub routes untested at small size
The stub routes of the oracle (reached things, holder stubs, the public through holders) decide nothing at small size: 12 small seeds fail alike with each taken away (`addresses::Rule` controls in `Model::view`), and the default tests pass without them. Histories reaching them want grants to things and no-role strongs to things whose record the node holds; held-model's own hand worlds are their controls meanwhile.

## Store entries under a thing not held
Seed 66, shrunk (fails on seed 0's world): `[New(1), New(3), Run, Give(0, 1, Holder::Node(2), Syncs), New(3), Give(3, 1, Holder::Public, Syncs), Pair(3), New(0), Rotate(0, 3), Run, Give(4, 3, Holder::Node(2), Syncs), Strong(2, None, 1), Give(3, 1, Holder::Thing(3), Syncs), Strong(2, None, 3)]` (`holds_on(0, 3, 4, ..)`, small size): "node 2 keeps 25 store entries under thing 3's unit, which it does not hold" (harness/history.rs:1361). Not an opens matter: node 2 holds thing 3 kept unread by its account's sync grant (given by node 4, of thing 3's admin account) and its strong, and the model's own `grants` and `strongs` list both ((3,7) Sync, strong (3,7)), yet its closure gives account 3 no record of model thing 7 ("not held"). Guessed: an oracle gap (held-model `closure` dropping a grant it lists, perhaps around the earlier `Rotate(0, 3)`), not checked.

## A storm past the delivery cap
Seed 52: node 3 steps most, one connection still taking a 5.8 MB transfer at the cap. The shrink makes no progress (each candidate runs to the cap). Not diagnosed (held while spec/sync-opens.md §6 is redesigned).

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send, as a Wants or Found was before its answer counted: none found. The opens' pushes (Units, HeadMoved) are statements acknowledged by their answers and stated again at the next take past what was acknowledged (spec/sync-opens.md §3 Statements); stream positions move on the peer's Applied, so a Stream lost with its connection is served again; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again, as spec/sync-streams.md §4 Refused says.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## A paired node holding no role on its account
`OSIS_SYNC_START=11232036507 OSIS_SYNC_SEEDS=1` fails "node 3, paired by node 0, holds no role on its account at quiet" (`OSIS_SYNC_SHRINK=1` shrinks it). Not traced; maybe issues/paired-node-grant-to-its-account.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
