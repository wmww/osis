# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`, oracle held-model `addresses::closure`) finds a node diverging from the model or the reference: store entries under a thing not held, a caught-up reader lacking a must-hold body, a storm, a node reading unlike the reference, a sync set holding a thing other than the model, a paired node with no role on its account, writes gone alike under a cover that turned invalid, an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

Seen with the oracle on the current design (every thing under its own address); full size at fdf3ed5645 fails 12 of 100 seeds (3, 12, 58, 66: a caught-up reader lacks a must-hold body; 11, 15, 63, 69: a paired node with no role; 14, 23: a sync set holding a thing as a stub where the model keeps it unread; 65, 88: a node reads unlike the reference). Small size, with backups and restores drawn among the faults, fails 13 of the first 400 seeds: 3, 216, 319, 387 (a must-hold body); 13, 167, 213, 369 (a paired node with no role); 52 (a value the model does not read); 225, 257 (a stub where the model holds nothing); 247, 275 (reads unlike the reference). Even seeds draw no faults, so 52, 216 and 225 fail on histories unchanged since restores were drawn. Every restore seed among them shrinks to a script with no restore, or fails the same with a restart in its place.

| Class | Seeds failing |
|---|---|
| Store entries under a thing the node does not hold | full size 66 (oracle, guessed) |
| A caught-up reader lacks a must-hold body at quiet | full size 3, 12, 58, 66 at fdf3ed5645; small size 3, 216, 319, 387 |
| A storm past the delivery cap | full size 52 |
| A node reads a thing unlike the reference | full size 65, 88; small size 247, 275 (247 shrunk below) |
| A node reads a value the model does not | small size 52 |
| A sync set holding a thing as a stub where the model holds none, or none where it has a stub | small size 225, 257 (shrinks to `[New(1), Strong(0, None, 0), Run, Give(1, 0, Holder::Public, Syncs), Remove(1, 0, Holder::Public)]` and fails so on seed 0's world); the reverse not seen in those 400 |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| A paired node holding no role on its account | small size 13, 167, 213, 369 |
| An engine Corrupt at the end of a history | none now |

## The oracle's stub routes untested at small size
The stub routes of the oracle (reached things, holder stubs, the public through holders) decide nothing at small size: 12 small seeds fail alike with each taken away (`addresses::Rule` controls in `Model::view`), and the default tests pass without them. Histories reaching them want grants to things and no-role strongs to things whose record the node holds; held-model's own hand worlds are their controls meanwhile.

## Store entries under a thing not held
Seed 66, shrunk (fails on seed 0's world): `[New(1), New(3), Run, Give(0, 1, Holder::Node(2), Syncs), New(3), Give(3, 1, Holder::Public, Syncs), Pair(3), New(0), Rotate(0, 3), Run, Give(4, 3, Holder::Node(2), Syncs), Strong(2, None, 1), Give(3, 1, Holder::Thing(3), Syncs), Strong(2, None, 3)]` (`holds_on(0, 3, 4, ..)`, small size): "node 2 keeps 25 store entries under thing 3's unit, which it does not hold" (harness/history.rs:1361). Not an opens matter: node 2 holds thing 3 kept unread by its account's sync grant (given by node 4, of thing 3's admin account) and its strong, and the model's own `grants` and `strongs` list both ((3,7) Sync, strong (3,7)), yet its closure gives account 3 no record of model thing 7 ("not held"). Guessed: an oracle gap (held-model `closure` dropping a grant it lists, perhaps around the earlier `Rotate(0, 3)`), not checked.

## A node reads a thing unlike the reference
Small seed 247, shrunk, fails the same with its restore replaced by a restart: `holds(1, &[New(0), Lossy(Loss { drop: 50, dup: 0, delay: 0, delay_ms: 312 }), Remove(2, 0, Holder::Node(1)), Run, Give(0, 0, Holder::Node(1), Reads), PowerOff(1), PowerOn(1), Give(0, 0, Holder::Public, Syncs), Strong(1, None, 0), Run], ..)`: node 1 reads nothing of thing 0 at quiet, where it holds read and the public sync. Not traced.

## A storm past the delivery cap
Seed 52: node 3 steps most, one connection still taking a 5.8 MB transfer at the cap. The shrink makes no progress (each candidate runs to the cap). Not diagnosed (held while spec/sync-opens.md §6 is redesigned).

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send, as a Wants or Found was before its answer counted: none found. The opens' pushes (Units, HeadMoved) are statements acknowledged by their answers and stated again at the next take past what was acknowledged (spec/sync-opens.md §3 Statements); stream positions move on the peer's Applied, so a Stream lost with its connection is served again; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again, as spec/sync-streams.md §4 Refused says.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## A paired node holding no role on its account
`OSIS_SYNC_START=167 OSIS_SYNC_SEEDS=1` fails "node 3, paired by node 1, holds no role on its account at quiet" (`OSIS_SYNC_SHRINK=1` shrinks it). Not traced; maybe issues/paired-node-grant-to-its-account.md.

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
