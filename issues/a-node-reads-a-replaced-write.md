# A node reads a write a later write replaced (world seed 973994985583)
> Summary: osis `promises::promises_hold_of_any_history_plain` fails at seed 973994985583 on main (25a8091238) as on the leave-rule branch: `crdt-ops: node 1 reads w:b.0 = 24 of CZr2HIZhAWNH6y6d8TqS, which a later write replaced` (core/osis/tests/it/world/check.rs:75). Untraced.
> Priority: critical
> Tags: tests, engine

Replay: `OSIS_WORLD_START=973994985583 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (fails after 85 steps; the history has shares, lowerings and removals by node 3, crashes, offline nodes and a `Fork(0, 3, 1, 106828)` near the end). Found by the leave-rule gate; the base binary (`tools/bin-at 25a8091238`) fails it alike, so the leave rule did not cause it.
