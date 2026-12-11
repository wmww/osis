# The world driver fails 2 of 160 seeds on main
> Summary: `promises_hold_of_any_history_plain` at `OSIS_FULL=1` fails seeds 21 (the admin reads nothing at an aspect a standing write set, after a writer is lowered to sync, granted write again and removed) and 70 (two readers read an aspect unlike). The gate's 16 seeds miss both. Untraced.
> Priority: normal
> Tags: osis, sync, tests

Both fail on main as it stands (checked at 058b39bd0a, the world's Interim for regranted nodes in place or not).

- Seed 21, shrunk (`driver::replay(21, 3, ...)`): `[Mint(0), Share(0, 0, 2, Write), Lower(0, 0, 2), Share(0, 0, 1, Write), Write(1, 0, 1), Write(1, 0, 1), Write(1, 0, 1), Write(0, 0, 1), Write(1, 0, 1), Lower(0, 0, 1), Run, Share(0, 0, 1, Write), Run, Remove(0, 0, 1)]`. Fails at world/check.rs:74 `common-synced: node 0 reads nothing at w:b.0 of .., set by a standing write`. Node 0 is the admin and wrote b.0 itself; it ends reading nothing there, not even its own value. Check first whether node 1's last write (made with write, then lowered) stands at node 0 or is undone, and whether an undone write leaves what it superseded superseded (spec/validity.md §2.3 Addenda) or the log misjudges it as standing.
- Seeds are of the driver at 08eb3fa037 (its draws moved since: replay there with `tools/bin-at`). Seed 70 (not shrunk: about 20 minutes under `OSIS_WORLD_SHRINK=1`): `convergence: holders of .. read w:a.0 unlike: [(1, Some(16)), (2, None)]`. Replay: `OSIS_WORLD_START=70 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`.
