# Sync differential: failing classes
> Summary: Classes of histories where the sync differential (`differential::histories_hold_their_closure_plain`) finds a node diverging from held-model or the reference: a stub the model does not follow (full-size seed 18), a thing kept unread behind its readers' head, a caught-up reader lacking a must-hold body, a dependent no reader of its unit can bridge (a spec or model choice), writes gone alike under a cover that turned invalid (no oracle excuse), an engine Corrupt last seen at an older tree.
> Priority: normal
> Tags: sync, engine, tests

Each class is either a sync bug or an oracle/spec gap; each wants a hand-written test once understood (notes/principles.md, Never pin a seed). Seeds move whenever commit bytes or delivery order change: work from the printed script. Replay a seed: `OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain` (add `OSIS_FULL=1` for full size: 3 accounts over 4 nodes; the 100 full-size seeds run in two `tools/heavy` holds of 50, about 120 s wall each). `OSIS_SYNC_SHRINK=1` shrinks a failing script, in a hold, from a copied test binary; it also says whether the shrunk script fails on seed 0's world. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`).

| Class | Seeds failing on main |
|---|---|
| A stub the model does not follow | full size 18 |
| A thing kept unread behind its readers' head | small `881276323559` (tools/known_failures.txt) |
| A caught-up reader lacks a must-hold body at quiet | small `684376802703` (tools/known_failures.txt) |
| A dependent no reader of its unit can bridge | small `229264942808` (tools/known_failures.txt) |
| Writes gone alike under a cover that turned invalid | none listed (a shrunk script from an older build) |
| An engine Corrupt at the end of a history | none now |

## A stub the model does not follow (full size 18)
"node 0's sync set holds thing 4 as Some(Stub), the model None". Node 0 holds thing 4 (minted by node 2 in a thing node 0's account reads by a grant; the public reads it too) as a stub alone, its node closure no reader of it; the model has it neither held nor followed. Not the sync-set rule for things the node closure reads (fails alike with it undone). Undiagnosed: start from which of held-model's stub routes (`View::followed`: opened keys, a held signal, a unit's reference or chain) should name thing 4, and which node rule brought it.

## A thing kept unread behind its readers' head
"node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep". Not shrunk. A full-size seed once showed the shape: node 1's account given sync on thing 0, removed, given read, removed and given sync again; node 1 kept thing 0 unread by the last grant's claim alone (the older claims' epochs not covering the removal) and stayed at that step while the readers' head moved two steps on.

## A caught-up reader lacks a must-hold body at quiet
"must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 2, ..)]". Not shrunk, not diagnosed.

## A dependent no reader of its unit can bridge (229264942808)
"node 1 reads thing 0 unlike the reference": node 1 none, the reference "v2". Accounts A0 (nodes 0, 2) and A1 (node 1). Node 0 mints thing 0 and gives A1 read. Node 1 mints thing 1 in it (a dependent of thing 0), then removes A1's strong to thing 0 and releases both. Node 2 writes a strong from thing 2 (independent, A1 writes it) to thing 1; A1 holds thing 2 by a strong.

A1's unit holds thing 2 and thing 1 (spec/sync-set.md §2 Sync unit), and Dependent entry would enter thing 0 read. But a node reading A1 holds a dependent of its unit only once a bridge logged it under A1's sync ID (Carriers), and a strong to a thing whose record the node does not hold makes nothing held. The only node reading A1 is node 1, which released thing 1; nodes 0 and 2 hold thing 1 but do not read A1. So node 1 never gets thing 1's record. held-model and the reference take thing 1's kind from the whole history and have node 1 reading things 0 and 1. The node follows the spec; the model is the wrong side. Options:
1. **Model**: held-model follows a strong in T's unit to a dependent only where a node reading T holds it; needs per-unit history-dependent state the model has avoided.
2. **Spec**: where a unit references a dependent D of X, the stub of X it carries also carries D's record, so a reader learns D's independent and enters X by Dependent entry. Keeps the property a user sees ("a strong to something I can read brings it"); costs a record per referenced dependent. Belongs with the dependent/independent design pass.
3. **Requirements**: a strong to another thing's dependent reaches its readers only through a node holding it; model that.

## Writes gone alike under a cover that turned invalid
Every node reads an older value than the reference. Shape (rebuild as a hand world): node 3 grants node 1's account write while node 2 grants it read, the roster settling at read. Node 1, writing for a while, snapshots thing 0 carrying v7. Nodes 0 and 3 drop v7's body (and their own later snapshot) as covered, then judge node 1's snapshot invalid. No valid body carrying v7 is left; every node reads v4, the reference (handed every commit whole) v7. The rule allows it (a body dropped under a cover that later turns invalid comes back from any copy, and with none left is gone at every node alike: notes/removal.md); the oracle has no excuse. Wanted: an excuse computed from the history (as `lost_writes` does for releases), or a rule that the drop should not happen (a cover from a writer whose role is contested not yet trusted).

## An engine Corrupt at the end of a history
"end of history: Some(Corrupt(\"a verified delta failed to decode again\"))": the end-of-history check (`Engine` drop, `checked_states`) decoding a stored streamed delta again (`apply::atomic::stream_stored`) failed. No current seed reaches it; its last failing history (full-size seed 9 at 78d1462a33, store faults `Disk(3, 23, Crash)`, `Disk(4, 18, Fail)`, `Disk(2, 6, Fail)`) passes on main as a script. An engine invariant break until shown otherwise. To see it again: `tools/bin-at 78d1462a33 OUT -p osis-sync`, then seed 9 at full size from `core/sync`; print `r`'s error in `stream_stored` to learn which page or chunk failed.
