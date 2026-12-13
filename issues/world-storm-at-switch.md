# Nodes pass a certificate copy they each judge outside S round for good
> Summary: World seed 371393660113 storms after `Switch(0, 0)`: three nodes pass one certificate copy round, each fetching it (its outside wait restarting), relaying it, dropping it as outside S's required set with no tombstone, and forgetting the blob (`Engine::unnamed_blob`), so the next showing fetches it again. Cause checked. The fix needs the node to keep knowing a dropped copy while a source shows it.
> Priority: normal
> Tags: sync, engine, tests

Replay: `OSIS_WORLD_START=371393660113 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. Fails at core/osis/src/net.rs:791 `manual net: a storm: 1997 deliveries this run, 2001 with the clock standing, queued 9`, at step 35 (`Switch(0, 0)` after `Quiet`). The shrink (`OSIS_WORLD_SHRINK=1`) ends on a script that is no storm at the full caps: trace the full script.

## Cause (checked, `OSIS_NODE_TRACE=all` and a probe in `want::judge`)
- After the switch, blob B of commit C under thing unit S is, by `Engine::blob_body`, the copy `(C, CopyOf { x, walk: false })`, a body `bodies_for` does not list (no meta at S), so `judge::outside` makes it unjudged until a complete pass of S begun after it came, then `MustNot(OutsideRequired)`: `Act::Unlog`, no tombstone (spec/sync-judgement.md §4 Tombstones).
- No entry names B then, so `Engine::unnamed_blob` drops B's row: a copy no tombstone names goes, even of a held commit.
- A peer still holding B (it fetched it later, so its wait runs on) shows it; B is unknown here, so its want (`streams::want::judge`, `ctx.ground.holds(b)` false) fetches it. It arrives (the outside wait restarts from the arrival), is relayed (`Added` to every peer), and leaves again a pass later.
- Nodes 0, 2 and 3 hold B in turn, two at a time, for good: the `+entry`/`-entry` lines of B cycle n0, n2, n3.

## Direction
- spec/sync-judgement.md §4 Wants already says a known blob (of a commit held or judged) is wanted as its body is: a dropped copy that stays known is judged outside again, never fetched. What is missing is the row's life.
- Tried: keep every blob row of a held or pending commit (a copy as a shared blob, seal gone). The seed then passes, but `growth::a_declined_grant_returns_storage_to_a_fresh_worlds` fails: each round leaves a `bp/` row of a copy of a held role commit, growth per round.
- Bound the row instead by what can show the copy again: kept while a source's presence row shows the blob (spec/sync-judgement.md §4 Rows), dropped with the last one. Needs `unnamed_blob` told whether any source shows the blob (presence rows are keyed by unit: the units to look under are the commit's, `Engine::sync_bodies`) and a re-judgement when a presence row goes (the `Known` feed). Or tombstone the own outside drop, which notes/sync-read.md (Waits) lists as rejected without a reason: settle which before building.
- Test: the corner as a sync world (a node dropping a copy outside S while a peer still shows it does not fetch it again), and the growth test above unchanged.

Also slow on this seed once the storm is gone: the `Quiet` after `Switch(0, 2)` (step 74) takes about 218 s, about 1,200 trial switches (issues/store-readings-rejudge-whole-node.md).

## Other seeds (cause unchecked, both on main without the forks-list change)
- `OSIS_WORLD_START=352987838595`: net.rs:791 `manual net: a storm: 2000 deliveries this run, 2001 with the clock standing, queued 8`, after 22 steps (`Mint(3), Release, Share(3, 0, 2, Sync), Share(3, 0, 1, Write), Share(3, 0, 2, Sync), Fork(0, 3, 2, 108893), Advance(2798386), Lower(2, 0, 1), Clear(1, 0, 0), Advance(3267260), Write(1, 0, 0), Remove(3, 0, 1), Switch(1, 0), Switch(3, 0), ...`).
- `OSIS_WORLD_START=352987838591`: hung past `OSIS_SEED_TIMEOUT_SECS` (last checkpoint core/engine/src/apply/validity.rs:1095); at a 150 s timeout, net.rs:791 `a storm: 146 deliveries this run, 67 with the clock standing, queued 14`.
