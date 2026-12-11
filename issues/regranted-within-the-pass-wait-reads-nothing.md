# A node granted read again within its lost-access pass wait reads nothing written meanwhile
> Summary: Since the lost-access pass gate waits on a blind store's stub unit (`opened_ids`), a node lowered to sync and granted read or above again before its pass ends (no drop) never reads what was written while it was lowered (convergence). Cause untraced. The world driver grants no node removed or lowered on a thing again (Interim).
> Priority: normal
> Tags: engine, sync, tests

Test: `promises::a_node_lowered_to_sync_and_granted_again_within_its_wait_reads` (osis `it`, ignored on this issue; seed 44 under `OSIS_FULL=1`, shrunk): admin 0 lowers writer 1 and admin 2 to sync, writes, removes 1 and grants 2 admin again; at the end `convergence: holders of .. read w:a.0 unlike: [(0, Some(1)), (2, None)]` (world/check.rs:37). Gate seed 205320784953 (a writer lowered, removed, then granted write again) fails alike. Both pass with the gate counting read units alone (, so the lowering dropped at once and the grant again fetched the thing anew).

Checked: node 2 never drops (no `lost access` in `OSIS_NODE_TRACE=all`): the grant comes within the wait, which ends it dropping nothing (spec/keys.md §15 When it learns it). Lead: what the raise from a blind store to read (spec/sync-judgement.md §6 Read and unread move) pulls anew, against what a drop and the reach again after it fetch; the write was made while node 2 held the thing in a blind store and still held its read secrets.

Once fixed: take the Interim out of `driver::share` and run the driver at `OSIS_FULL=1`.
