# A world's call waits on nothing due after Lose and Quiet (seed 525033211391)
> Summary: `promises_hold_of_any_history_plain` seed 525033211391 panics `manual net: a call waits on nothing due within an hour` at its last step, `Quiet` after `Lose(1)`, on main at 247baa2629 too. Untraced.
> Priority: normal
> Tags: sync, tests

Replay: `OSIS_WORLD_START=525033211391 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`. Failing assertion: core/osis/src/net.rs:699 `manual net: a call waits on nothing due within an hour`.

Steps (41): `[Mint(1), Run, Device(3, 1, Unsynced), Write(1, 0, 1), Write(1, 0, 0), Write(1, 0, 1), Quiet, Write(1, 0, 0), Share(1, 0, 3, Write), Advance(3113087), Remove(1, 0, 3), Write(1, 0, 0), Share(1, 0, 3, Write), Write(3, 0, 1), Write(1, 0, 0), Restart(1), Hold(1, 0, 0), Share(1, 0, 2, Write), Write(3, 0, 1), Offline(2), Clear(1, 0, 0), Clear(2, 0, 0), Write(0, 0, 0), Release, Advance(2005386), Write(2, 0, 1), Write(3, 0, 0), Lower(1, 0, 2), Write(0, 0, 0), Lose(0), Write(1, 0, 1), Release, Mint(0), Fork(1, 0, 3, 13380), Lower(1, 0, 3), Clear(2, 0, 1), Write(1, 1, 1), Remove(1, 0, 3), Clear(1, 0, 0), Lose(1), Quiet]`. Next: shrink it and find which wait no peer or timer ends.
