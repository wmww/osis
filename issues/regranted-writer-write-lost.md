# A regranted writer's write never reaches the admin (world seed 73)
> Summary: `promises_hold_of_any_history_plain` at `OSIS_FULL=1` fails seed 73 alone of 160 (`crdt-ops: node 0 reads w:b.0 = 6 .., which a later write replaced`): a writer lowered to sync and granted Write again writes, then reads nothing, and its write never reaches the admin. Untraced.
> Priority: normal
> Tags: osis, sync, tests

Replay: `OSIS_FULL=1 OSIS_WORLD_START=73 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`; shrunk: `driver::replay(73, 3, &[Mint(0), Write(0, 0, 1), Share(0, 0, 2, Write), Write(2, 0, 0), Share(0, 0, 1, Sync), Lower(0, 0, 2), Share(0, 0, 2, Write), Write(2, 0, 1)])`. It fails the same with forks in the driver.

No crdt fault: node 2, lowered to sync and granted Write again (`Lower(0, 0, 2)` then `Share(0, 0, 2, Write)`), writes 9 at `w:b.0` over the 6 it reads while node 0 is offline; at the next `Run` (meeting only node 1) node 2 reads nothing there, and at quiet node 0 still reads 6. Trace first why node 2 loses its read after that `Run`. Same family: issues/claimants-moved-while-away.md (a notice that reaches only connections up at an event).

More shrunk shapes of the family (gate seeds with forks in the driver; neither needs a fork): `driver::replay(417567612312, 3, &[Mint(2), Write(2, 0, 0), Share(2, 0, 1, Sync), Restart(1), Run, Remove(2, 0, 1), Mint(2), Share(2, 0, 1, Write)])` (convergence: the regranted writer and the admin read unlike) and `driver::replay(417567612320, 3, &[Mint(2), Share(2, 0, 0, Write), Lower(2, 0, 0), Quiet, Share(2, 0, 0, Admin), Lower(2, 0, 0), Remove(2, 0, 0), Mint(2), Share(2, 1, 1, Admin), Share(2, 0, 0, Write)])` (the regranted node's redeem: "link: no holder answered"). The world driver grants no node removed or lowered on a thing again meanwhile (Interim in `driver::play`, `Step::Share`); replay these with it taken out.
