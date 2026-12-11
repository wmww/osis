# The world driver fails some of 160 seeds on main
> Summary: `promises_hold_of_any_history_plain` at `OSIS_FULL=1` fails seeds 73 (`crdt-ops: node 0 reads w:b.0 = 6 .., which a later write replaced`) and 56 (issues/regranted-locator-unanswered.md). The gate's seeds pass. Not shrunk, untraced.
> Priority: normal
> Tags: osis, sync, tests

Replay: `OSIS_WORLD_START=<seed> OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`; `OSIS_WORLD_SHRINK=1` shrinks (a heavy hold). The earlier seed 21 and the gate's 359339676075 pass since the opens fixes of issues/regranted-locator-unanswered.md.

- Seed 73 is no crdt fault but a regranted writer's: node 2, lowered to sync and granted Write again (`Lower(0, 0, 2)` then `Share(0, 0, 2, Write)`), writes 9 at `w:b.0` over the 6 it reads while node 0 is offline; at the next `Run` node 2 reads nothing there, and at quiet node 0 still reads 6 (9 never reaches it). Trace first why node 2 loses its read after that `Run` (it meets only node 1 then), next to issues/regranted-locator-unanswered.md.

- Seed 208556610737 (gate size, seen by gate-tail at about 042aee3977): `MissingChain` pending at quiet. Not replayed on current main; may be a face of issues/stranger-pends-removed-readers-commit.md.
