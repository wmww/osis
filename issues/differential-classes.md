# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`, oracle held-model `addresses::closure`) finds a node diverging from the model or the reference: a caught-up reader lacking a must-hold body, a stub that never judges a role entry whose signer's record blob it dropped, a sync set holding a stub where the model holds none (an oracle gap), a storm, a node reading unlike the reference, a paired node with no role on its account, an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Its classes are faces of issues/diverged-while-held.md.

Each class is a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`; `played_with` to probe the world after).

At dbd0c813b1 full size fails 7 of 100 seeds (8 with rows: 66 added) and small size (backups and restores among the faults) 7 of the first 400; even seeds draw no faults.

| Class | Seeds failing | Verdict |
|---|---|---|
| A caught-up reader lacks a must-hold body at quiet | full 3, 9, 25, 66, 84; small 3, 216, 319, 387 | not traced. Rows per shown entry (streams, piece 2 in part) left 3, 9, 25 and 84 failing and added 66: there no source's stream ever announces the body to the reader (probed: every announcement of its blob reached nodes that then held it), so the gap is in what the holder serves or what the reader counts caught up, not a declined entry |
| A stub never judges a role entry: the signer's record blob dropped as unneeded | full 14 | sync/engine bug, cause checked; a convergence face (below) |
| A sync set holding a stub where the model holds none | small 225, 257 | oracle gap, cause checked (below) |
| A storm past the delivery cap | full 79 | not traced |
| A node reads a thing unlike the reference | full 88; small 696682297340 | not traced |
| A paired node holding no role on its account | small 167 | not traced |
| An engine Corrupt at the end of a history | none now | below |

## The oracle's stub routes untested at small size
The stub routes of the oracle (reached things, holder stubs, the public through holders) decide nothing at small size: 12 small seeds fail alike with each taken away (`addresses::Rule` controls in `Model::view`), and the default tests pass without them. Histories reaching them want grants to things and no-role strongs to things whose record the node holds; held-model's own hand worlds are their controls meanwhile.

## A stub where the model holds none
Shrunk (small 225, 257; fails on seed 0's world): `[New(1), Strong(0, None, 0), Run, Give(1, 0, Holder::Public, Syncs), Remove(1, 0, Holder::Public)]`. Node 0 wants thing 0 (its strong, the record not held) and names it at the run. Node 1's grant of public sync is a write, and node 1 answers the want at once (spec/sync-opens.md §4 Wanted: once it can); the Found with the record is delivered at the next run, after the removal. Node 0 holds the record, so its strong makes thing 0 a stub, and a held strong keeps the record (spec/history.md §12 What a held thing needs): the node is right. With a `Run` between the grant and the removal the model agrees. Cause: the oracle learns records found by a want only at quiet runs (`Model::find` at `model_now`), so a want answered between two quiets is missed. Not fixed: the answer arrives only if delivered (a loss resets the connection and the peer answers on the next one only if it still can), so an exact oracle needs a may-hold set of records findable at some step between quiets for a thing the account wanted at the last quiet, both outcomes allowed for those alone; never a wider excuse.

## A stub never judges a role entry: its signer's record blob dropped
Shrunk (full 14; fails on seed 0's world): `[New(3), Pair(3), Run, Write(4, 0), Strong(1, None, 0), Give(4, 0, Holder::Public, Syncs)]` (`holds_on(0, 3, 4, ..)`): "node 1's sync set holds thing 0 as Some(Stub), the model Some(Unread)". Without node 4's `Write`, or with node 3 giving the grant, it passes. Node 1 (another account) finds thing 0 by the public's grant and follows it as a stub; the grant, by node 4's node thing (paired into the account), stays pending at node 1 on `MissingChain(<node 4's node thing>)`. Traced: in the delivery bringing the grant's entry and two record blobs, `cert_blobs_missing` (sync read/live.rs) judges both record blobs unneeded (no record they carry is among `Engine::certificate_records` yet, nothing awaits it yet) and drops their entries, refusing them at the source, before the grant's entry is taken; the grant then awaits the signer's record, whose loose copy went with its carrier (`Loose`, `forget_carrier`). The rows stay shown at the source, but nothing re-judges a record blob when a commit comes to await a record it carries. It is a face of notes/convergence-design.md (a fetch not made is a verdict, judged again when an input moves): the blob's row stands at the source, so rows and re-judgement (build piece 2) dissolve it once the record blob's verdict reads what awaits the records it carries (`waits::awaits_record`) among its inputs. Ordering the judgement after the delivery's entries would not: the awaiting commit may come in a later delivery. Wants a hand test at the sync layer.

## Lost messages
A grep over every message sent once (pushes and requests in osis-sync) for state counted done on send, as a Wants or Found was before its answer counted, found none; a test or Hit of a sharing point lost with its connection was such state until `Opens::release` re-marked it (spec/sync-opens.md §5 Re-marking). The opens' pushes (Units, HeadMoved) are statements acknowledged by their answers and stated again at the next take past what was acknowledged (spec/sync-opens.md §3 Statements); stream positions move on the peer's Applied, so a Stream lost with its connection is served again; stranded reports and deposits count on their answers; a refusal mark lifted on serving is lifted by the event being served again, as spec/sync-streams.md §4 Refused says.

## Writes gone alike under a cover that turned invalid
Its cause and shape: issues/covered-drop-final.md.

## A paired node holding no role on its account
`OSIS_SYNC_START=167 OSIS_SYNC_SEEDS=1` fails "node 3, paired by node 1, holds no role on its account at quiet". Not traced. Small 13 failed so from a Hit of the account's sharing point lost with its connection after `acked_pos` had passed it (spec/sync-opens.md §5 Re-marking), now re-marked.

## A storm past the delivery cap
Full 79: one run past the cap. Not traced (the shrinker makes no progress on storms: notes/test-harnesses.md).

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
