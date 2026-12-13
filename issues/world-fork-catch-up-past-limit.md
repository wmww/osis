# A node back after a fork history catches up past the limit
> Summary: World driver seed 5025486781 (99 steps, a fork early on): node 3, back online, catches up on a thing in 132 s of model time, past the 60 s limit (`world/mod.rs:389`). Fails on main's code alike; cause untraced.
> Priority: normal
> Tags: osis, sync, tests

Replay: `OSIS_WORLD_START=5025486781 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it promises_hold_of_any_history_plain -- --include-ignored` (deterministic, about 20 s). Fails with
`core/osis/tests/it/world/mod.rs:389: node 3, back, caught up on inbgPMaRip5t2rdlgo4Z in 132363 ms, past 60000`.

The history forks thing 1 between nodes 0 and 1 at step 4, with switches, lowerings to sync and device faults after. Met by the untested-2 gate; that branch changes no code the world reaches here (the failure stays with its code changes reverted).
