# Sync differential: failure classes beyond the gate's seeds
> Summary: the sync differential: no full-size seed fails; at small size: entries waiting for a read secret, not parked, a live secrets index unlike the store opened afresh, a node keeping a thing unread at a step behind its readers' head.
> Priority: normal
> Tags: sync, engine, tests

Seeds move whenever commit bytes or delivery order change: work from the scripts, and turn each class into a hand-written test (notes/principles.md, Never pin a seed). Replay a seed: `OSIS_FULL=1 OSIS_SYNC_START=<n> OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact differential::histories_hold_their_closure_plain`; the 100 run in two `tools/heavy` holds of 50 (`OSIS_SYNC_START=0`/`50`, `OSIS_SYNC_SEEDS=50`; about 170 s wall each at load 100). A failing check prints the history as a script; `OSIS_SYNC_SHRINK=1` shrinks it, in a hold, from a copied test binary (edits to the tree then do not rebuild under it); the seed timeout counts per candidate, so a full-size shrink needs no raised `OSIS_SEED_TIMEOUT_SECS`. A script replays in a scratch test (`differential::holds_on(0, 3, 4, &script, String::new(), false)`: full size is 3 accounts over 4 nodes). Each seed below fails on main.

| Class | Seeds (full size) |
|---|---|
| Entries waiting for a read secret, not parked | none at full size; small size `OSIS_SYNC_START=940149075780` |
| A node's live secrets index differs from its store opened afresh (`check_index`: `Table("secrets", ..)`) | small size: none fails now (`OSIS_SYNC_START=2592891347` passes) |
| A node keeps a thing unread at a step behind its readers' head | small size `OSIS_SYNC_START=881276323559` |

Shrink from the seed with the property's shrinker: a replayed script does not shrink.

## Entries waiting for a read secret, not parked
Small size `OSIS_SYNC_START=940149075780` ("node 1: entries waiting for a read secret, not parked"). Not shrunk.

## A node keeps a thing unread at a step behind its readers' head
Small size `OSIS_SYNC_START=881276323559` ("node 0 keeps thing 0 unread at step .. (3 deep), its readers' head is 5 deep"). Not shrunk, not diagnosed.
