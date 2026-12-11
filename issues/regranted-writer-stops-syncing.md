# A writer removed and granted write again stops syncing once granted a third time
> Summary: World seed 17740497786 (no Interim) shrinks to a writer removed, granted write again, then granted write once more after a write: at that grant it closes its connection to the admin and never dials again, so it reads nothing written since (convergence). Cause untraced past the close. The world driver grants no node removed or lowered on a thing again (Interim).
> Priority: normal
> Tags: sync, tests

Reproducer (with the driver's regrant Interim, `driver::share`, taken out): `OSIS_WORLD_START=17740497786 OSIS_WORLD_SEEDS=1` osis `it` `--ignored promises::promises_hold_of_any_history_plain`, shrunk to `[Mint(0), Share(0, 0, 1, Write), Remove(0, 0, 1), Quiet, Share(0, 0, 1, Write), Write(0, 0, 1), Share(0, 0, 1, Write)]`, failing `convergence: holders of .. read w:b.0 unlike: [(0, Some(1)), (1, None)]` (world/check.rs:37). As a test: `driver::replay(17740497786, 3, &[..])` with those steps. It fails on fe7e1f62e4 too (before the opens fixes that closed the removal half of this family).

Checked with `OSIS_NODE_TRACE=all`: the removal is served and node 1 drops T; the first grant again is redeemed and node 1 reads T again (open at read, pulled). At the third grant node 1 writes (its redeem of the new locator, or the grant's apply), then closes its one connection to node 0 (`close c2`, a connection proving what it acts for no more: spec/sync-opens.md §1, a dialer dials again) and dials nothing after; node 0's new write never reaches it. Lead: why node 1 closes (which thing it now acts for that c2 did not prove) and why the redial spec/sync-opens.md §1 requires does not happen.

The issue's earlier shape (a former admin granted again, gate seed 417567612320) passes and runs as `promises::a_former_admin_granted_again_redeems_the_locator`.
