# A caught-up reader lacks a must-hold role body at quiet (sync seed 121445710680)
> Summary: osis-sync `forks::a_store_serves_every_side_of_a_fork_plain` fails at seed 121445710680 on main (01e506afcb) as on the leave-rule branch: `must-hold bodies a caught-up reader lacks at quiet`, holder 2 holding a role commit (`roles.0`, `secrets.0` of one thing) as Must, reader 3 (synced at Read) holding neither entry nor body. Untraced.
> Priority: critical
> Tags: tests, sync

Replay: `OSIS_SYNC_START=121445710680 OSIS_SYNC_SEEDS=1 cargo test -p osis-sync --test it -- --ignored --exact forks::a_store_serves_every_side_of_a_fork_plain`. Found by the leave-rule gate; the base binary (`tools/bin-at 01e506afcb`) fails it alike, so the leave rule did not cause it.
Possibly the class issues/diverged-while-held.md records ("caught-up reader lacks a must-hold body"); not checked.

Seed 300081142576 fails alike (holder 2, reader 4, a role commit of `roles.0` and `secrets.0`; core/sync/tests/it/harness/mod.rs:1545), on the opens-followup-5 gate and on its base 9ce6831387 (`tools/bin-at`).
