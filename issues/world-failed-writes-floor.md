# The world property's failed-writes floor is missed at some offsets
> Summary: `promises_hold_of_any_history_plain` fails its coverage floor "durable writes failed" (7 over 16 seeds, floor 8) at gate offset 459769334410 on main (22c8e9a8ba and 8a54ced511 alike): a floor a fair draw of seeds misses, not a broken promise.
> Priority: normal
> Tags: tests, osis

Replay: `OSIS_WORLD_START=459769334410 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (14 s). Every promise holds; only `reach_floor("durable writes failed", .., 1, 2)` fails (least 0 in a seed).

Cause (guessed): `Step::FailWrite` (6 of the driver's 100 draws) fails a write only where the step that follows writes durably; since forks are on (287b81e37d, 8a54ced511) fewer draws reach one, so 1 per 2 seeds sits near the mean and a 16-seed window can fall under it.

Direction: make the step fail a write it can count on (e.g. run a write under the fault), or set the floor from the measured distribution over many offsets, so no fair offset misses it.
