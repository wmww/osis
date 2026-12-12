# A node in an honest world history is told it lost access (world seed 110048657580)
> Summary: osis `promises::promises_hold_of_any_history_plain` fails at seed 110048657580 on main (9ce6831387) as on the leave-rule review: a node is notified `LostAccess` on a thing in an honest run (`ManualNet::expect`, core/osis/src/net.rs:646). Untraced.
> Priority: critical
> Tags: tests, engine

Replay: `OSIS_WORLD_START=110048657580 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (fails after 96 steps; the history has lowerings, self-clears, removals, two forks, device crashes and losses, offline nodes and switches). Found by the leave-rule review's gate; the base binary (`tools/bin-at 9ce6831387`) fails it alike, so the review's change did not cause it.

Direction: shrink the script (`driver::replay`), then find whether the node's walk wrongly reads its own read access removed (perm) or the world driver expects access the history took (driver bookkeeping, as in issues/regranted-on-a-fork.md).
