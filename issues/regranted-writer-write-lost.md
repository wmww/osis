# A regranted writer's write never reaches the admin (world seed 73)
> Summary: `promises_hold_of_any_history_plain` at `OSIS_FULL=1` fails seed 73 alone of 160 (`crdt-ops: node 0 reads w:b.0 = 6 .., which a later write replaced`): a writer lowered to sync and granted Write again writes, then reads nothing, and its write never reaches the admin. Not shrunk, untraced.
> Priority: normal
> Tags: osis, sync, tests

Replay: `OSIS_FULL=1 OSIS_WORLD_START=73 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`; `OSIS_WORLD_SHRINK=1` shrinks (a heavy hold).

No crdt fault: node 2, lowered to sync and granted Write again (`Lower(0, 0, 2)` then `Share(0, 0, 2, Write)`), writes 9 at `w:b.0` over the 6 it reads while node 0 is offline; at the next `Run` (meeting only node 1) node 2 reads nothing there, and at quiet node 0 still reads 6. Trace first why node 2 loses its read after that `Run`. Same family: issues/claimants-moved-while-away.md (a notice that reaches only connections up at an event).
