# A locator redeemed from an offline or held-back node never joins
> Summary: `promises::promises_hold_of_any_history_plain` fails on main at OSIS_WORLD_START=990774921955: node 1 redeems node 0's locator and does not join within 30 s (bound 0). Untraced.
> Priority: normal
> Tags: osis, sync, tests

Replay: `OSIS_WORLD_START=990774921955 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (12 to 30 s). Three more seeds fail the same way, 3 of the 16 one gate ran, and alike at 9a9b8f874f: 286261398940, 286261398944, 286261398946.

core/osis/tests/it/world/mod.rs:740: "node 1 joined yPRTPQErBkkQYGu980HH by node 0's locator in 30000 ms, past 0", after 52 steps, the last `Offline(0), Clear(0, 2, 0), Hold(0, 5, 3), Fork(2, 0, 2, 28774)`. `World::redeem` releases every hold first, so the join is judged on links that deliver.

**Cause**: not traced. Guess to check first: whether node 0 is still offline when its locator is redeemed (the last `Offline(0)` with no `Restart(0)` after it), which would make the world driver's bound wrong and not the product.
