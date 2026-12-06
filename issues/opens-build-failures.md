# osis-sync tests failing on the opens rebuild
> Summary: on branch `opens-build` (notes/opens-design.md) five osis-sync tests fail that pass on main, causes not traced: costs at reconnect and quiet start, a stub's role entries, kept bytes. Each is a lead into the rebuild, to fix before it lands.
> Priority: critical
> Tags: sync, tests

Run: `cargo test -p osis-sync --test it -- <name>`.
- `idle::an_idle_reconnect_sends_reads_and_judges_the_same_at_10n_spec_sync_streams_4`: `with a reader: 5272 bytes at n, 5437 at 10n` (idle.rs:85; on main it passes this and fails later, tools/known_failures.txt). An idle reconnect sends no Units (checked); both sides send Want for commits neither holds (Wanted entry none), more at 10n: a lead that something during the shared fixture's setup leaves bodies missing.
- `read::a_start_after_a_session_finds_nothing_owed_at_n_and_10n_spec_sync_judgement_3`: `(engine, store) commits per node's quiet start: [(0, 2), (0, 1), (0, 0), ...]` (read.rs:2896): a start with nothing new commits store transactions; guessed: opens' `follow_kept` computing a member or an open other than its rows hold.
- `holding::an_ended_way_found_keyless_drops_its_copy_spec_permissions_3`: `Alice reads T0 through T1` (holding.rs:1012): node 0 holds T0 as a stub, shared with node 1 within T1's open, yet never takes T0's record (`record held false`).
- `growth::a_node_restored_from_a_backup_is_counted_holding_nothing_it_lacks_spec_sync_streams_4` (growth.rs:1396: node 0 counts node 1 holding what it lacks) and `growth::a_make_keeps_no_commit_blob_bytes_once_its_holds_part_is_covered_spec_sync_store_5` (growth.rs:1424: node 1 keeps a blob's bytes under a thing unit, no record blob).
