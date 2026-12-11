# The world driver fails some of 160 seeds on main
> Summary: `promises_hold_of_any_history_plain` at `OSIS_FULL=1` fails seeds 73 (`crdt-ops: node 0 reads w:b.0 = 6 .., which a later write replaced`), 75 and 89 (a commit pends `MissingChain` at quiet, the pending party no removed node) and 56 (issues/regranted-locator-unanswered.md). The gate's seeds pass. Not shrunk, untraced.
> Priority: normal
> Tags: osis, sync, tests

Replay: `OSIS_WORLD_START=<seed> OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`; `OSIS_WORLD_SHRINK=1` shrinks (a heavy hold). The earlier seed 21 and the gate's 359339676075 pass since the opens fixes of issues/regranted-locator-unanswered.md.

- Seeds 75 and 89 are outside stranger-pends-removed-readers-commit's Interim; check first whether the pending commit is a holder's keys commit there too (that issue's cause).
- Seed 73: check whether the replacing write stands at node 0 or is undone, and whether an undone write leaves what it superseded superseded (spec/validity.md §2.3 Addenda) or the log misjudges it as standing.
