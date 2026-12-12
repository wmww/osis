# Two readers on one fork side read a value unlike
> Summary: World seed 953788512289 fails `sides_read_alike`: nodes 1 and 2, on one side of a fork, read `w:a.0` of one thing as 24 and 21 at quiet. Untraced; fails before and after the blind-store want change (fa59081720): fails at 1473804622 too.
> Priority: normal
> Tags: sync, engine, tests

**Replay**: `OSIS_WORLD_START=953788512289 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (120 steps, three forks; ends `... Fork(2, 0, 2, 51969), Write(1, 2, 0), Fork(3, 2, 0, 7652), Clear(1, 2, 0)`). Panics: `forks: side of node 2 on <thing> reads w:a.0 unlike: [(1, Some(24)), (2, Some(21))]`.

Untraced: shrink it (`OSIS_WORLD_SHRINK=1`, under `tools/heavy`) and trace which write each reader lacks.
