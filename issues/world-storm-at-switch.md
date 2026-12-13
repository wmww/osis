# A world storms at a switch after quiet (seed 371393660113)
> Summary: `promises_hold_of_any_history_plain` seed 371393660113 storms (`ManualNet`: 1997 deliveries this run, 2001 with the clock standing, queued 9) at its last step, `Switch(0, 0)` after `Quiet`, on main at 2f36611f66 and with the blob walk table alike. Untraced.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_WORLD_START=371393660113 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. Failing assertion: core/osis/src/net.rs:791 `manual net: a storm: 1997 deliveries this run, 2001 with the clock standing, queued 9`.

Steps (35): `[Mint(3), Lose(0), Clear(3, 0, 0), Write(3, 0, 1), Mint(0), Hold(2, 1, 0), Write(3, 0, 1), Restart(1), Run, Run, Device(1, 1, Fail), Write(0, 1, 1), Write(3, 0, 1), Write(3, 0, 0), Fork(0, 3, 1, 58571), Share(0, 1, 1, Sync), Share(0, 1, 3, Sync), Lose(2), Share(0, 1, 0, Write), Lose(2), Device(3, 0, Fail), Write(0, 0, 0), Remove(3, 0, 2), Share(3, 0, 2, Write), Clear(1, 0, 0), Share(0, 1, 3, Admin), Hold(1, 5, 0), Share(0, 1, 0, Admin), Clear(0, 1, 0), Write(0, 1, 1), Hold(3, 3, 1), Release, Device(0, 1, Fail), Quiet, Switch(0, 0)]`. Next: shrink it, trace with `OSIS_NODE_TRACE=all` and print the two rules undoing each other (notes/test-harnesses.md, Storms and oracle fixes).
