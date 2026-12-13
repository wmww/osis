# A fork's side reads unlike at quiet
> Summary: The world driver's `sides_read_alike` (promise `forks-permanent`) fails at seed 505300658765 on main: two nodes of one fork side read a different `w:b.0`. Cause untraced.
> Priority: normal
> Tags: osis, engine, sync, tests

`promises::promises_hold_of_any_history_plain`, seed 505300658765, fails on origin/main 1d6bc92250 and with the gate-time branch alike (found by its gate):

`core/osis/tests/it/world/check.rs:103`: `forks: side of node 2 on wVmoXXhd_K1-m0sJSxd7 reads w:b.0 unlike: [(0, Some(22)), (2, Some(23))]`, after 120 steps (the script is printed by the run; it holds `Fork(1, 2, 3, 84602)`).

Replay: `OSIS_WORLD_START=505300658765 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. Next: shrink it, then find which of the two nodes misses or misreads the other's write on its side.
