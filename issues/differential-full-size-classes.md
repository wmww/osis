# Sync differential: failure classes beyond the gate's seeds
> Summary: the sync differential: 14 of 100 full-size seeds fail (12 a stub the node holds that the model does not and 3 a value the model does not read, both from the grant-signal let-go pair; 45 a thing kept unread behind its readers' head); at small size also a model's kept-unread thing the node lacks (seed 2, same pair), a read chain no reader logged, a caught-up reader lacking a must-hold body.
> Priority: normal
> Tags: sync, engine, tests

Seeds move whenever commit bytes or delivery order change: work from the scripts, and turn each class into a hand-written test (notes/principles.md, Never pin a seed). Replay a seed: `OSIS_FULL=1 OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain`; the 100 run in two `tools/heavy` holds of 50 (`OSIS_SYNC_START=0`/`50`, `OSIS_SYNC_SEEDS=50`; about 170 s wall each at load 100). A failing check prints the history as a script; `OSIS_SYNC_SHRINK=1` shrinks it, in a hold, from a copied test binary (edits to the tree then do not rebuild under it); the seed timeout counts per candidate, so a full-size shrink needs no raised `OSIS_SEED_TIMEOUT_SECS`. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`: full size is 3 accounts over 4 nodes). Each seed below fails on main.

| Class | Seeds (full size) |
|---|---|
| A stub the node holds that the model does not | 0, 8, 17, 18, 23, 28, 30, 43, 58, 64, 78, 84 ("node N's sync set holds thing K as Some(Stub), the model None"); small size `OSIS_SYNC_START=587438774350` |
| A thing the model keeps unread that the node does not hold | small size: the default seed 2 ("node 0's sync set holds thing 0 as None, the model Some(Unread)") |
| A sync holder reads a thing through a read chain no reader logged ("node 1 reads thing 0 unlike the reference") | small size `OSIS_SYNC_START=527365123461` |
| A node keeps a thing unread at a step behind its readers' head | 45 ("node 1 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep"); small size `OSIS_SYNC_START=881276323559` |
| A caught-up reader lacks a must-hold body at quiet | small size `OSIS_SYNC_START=684376802703` |

Shrink from the seed with the property's shrinker: a replayed script does not shrink.

## The grant-signal let-go pair (a stub the node holds that the model does not; a thing the model keeps unread that the node does not hold)
Bisected: full-size seed 0 passes at 3f7b4c7fa5 and fails from 8bbc9a03fa (the oracle lets a signal go once the grant it tells of ended at the holder's node); small default seed 2 passes at 01cfc274be~1 and fails from 01cfc274be (the engine's let-go). The engine and the oracle judge "the grant has ended here" differently: read both against spec/sync-inbox.md §5 (Grant signal) before touching either. 587438774350 is likely the same class. Full-size seed 3 ("node 1 reads thing 0: Some(Str(\"v16\")), the model does not") is too: it passes at 3f7b4c7fa5, fails from 8bbc9a03fa, and passes on main with both halves reverted.

## A node keeps a thing unread at a step behind its readers' head
Small size `OSIS_SYNC_START=881276323559` ("node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep"). Not shrunk, not diagnosed. Full-size seed 45 reaches it too: node 1's account was given sync on thing 0, removed, given read, removed and given sync again (it reads no roster since); node 1 keeps thing 0 unread by the last grant's claim alone (the older claims' epochs do not cover the removal, so it takes none of them) and stays at that step while the readers' head moves two steps on. On main with both halves of the let-go pair reverted it fails earlier, as "node 2's sync set holds thing 2 as None, the model Some(Stub)": thing 2 (account 1's inbox, which the public reads) is named by a grant fire held in account 0's inbox thing 1, which node 2 reads; the model counts that held-history weak (`history::Model::of`), node 2 holds no stub. Replay it once the let-go rule is gone before reading either.

## A sync holder reads a thing through a read chain no reader logged (527365123461)
Shrunk at small size (2 accounts, 3 nodes) to 13 steps, failing alike in seed 0's world: `[New(2), Run, Give(0, 0, Holder::Node(1), Syncs), Give(2, 0, Holder::Public, Reads), Run, New(2), RemoveHolder(0, 0, Holder::Public), New(2), Run, New(0), Give(0, 3, Holder::Node(1), Reads), Strong(1, None, 0), Give(0, 0, Holder::Thing(3), Reads)]`. Node 1's account holds sync on thing 0 and read on thing 3, then thing 3 is granted read on thing 0; node 1 holds thing 0 by a strong (kept unread) and thing 3 as a stub. The reference and held-model read thing 0 at node 1 through the chain; node 1 reads none, its roster lacking thing 3's grant (it reads no roster of thing 0). By notes/stubs.md (A chain no reader of the unit can see enters nothing) the node looks right: no reader of node 1's local part logged a sync-only cut naming thing 3, so nothing names the chain to it. Not settled: whether held-model's `entry::Know` counts the chain here (thing 3's stub, its keys held, opening it) and why; read that first, then the engine's claimants of thing 0's sync ID.

## A caught-up reader lacks a must-hold body at quiet
Small size `OSIS_SYNC_START=684376802703` ("must-hold bodies a caught-up reader lacks at quiet (holder, reader, S, commit): [(0, 2, ..)]"), failing on main (a gate's base replay). Not shrunk, not diagnosed.
