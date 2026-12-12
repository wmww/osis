# A node in an honest world history is told it lost access (world seed 110048657580)
> Summary: osis `promises::promises_hold_of_any_history_plain` fails at seeds 110048657580 and 51 on main (and 32 with the never-held check on, branch `removal-proof-wip`) (9ce6831387) as on the leave-rule review: a node is notified `LostAccess` on a thing in an honest run (`ManualNet::expect`, core/osis/src/net.rs:646). Untraced.
> Priority: critical
> Tags: tests, engine

Replay: `OSIS_WORLD_START=110048657580 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (fails after 96 steps; the history has lowerings, self-clears, removals, two forks, device crashes and losses, offline nodes and switches). Seed 693923719376 fails alike on fac884b897 (the verdicts-12 gate; its base binary fails it too). Seed 51 fails alike (`OSIS_WORLD_START=51`, the OSIS_FULL sweep after the lost-access forgetting landed; its base 3adbcee365 fails it too). Found by the leave-rule review's gate; the base binary (`tools/bin-at 9ce6831387`) fails it alike, so the review's change did not cause it.

From 27f5a0f760 on the seed passes its history (pairing writes one commit fewer, so the seed draws another history; a leave's own `lost_access` is no longer told since "engine: a node leaving a thing ... is told no lost access", which may or may not be this case): replay on a binary of 9ce6831387 (`tools/bin-at`), or shrink there first.

Direction: shrink the script (`driver::replay`), then find whether the node's walk wrongly reads its own read access removed (perm) or the world driver expects access the history took (driver bookkeeping, as in issues/regranted-on-a-fork.md).
