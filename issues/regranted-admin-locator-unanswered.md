# A node lowered and removed, granted write again, redeems no locator
> Summary: World seed 17740497786 (no Interim): node 2, given write, sync, read and write on T over time, lowered and removed, is granted write again and its redeem of node 0's locator ends "link: no holder answered". Cause unchecked; likely issues/regranted-after-removal-reads-nothing.md's (a removed node never served its removal). The world driver grants no node removed or lowered on a thing again (Interim).
> Priority: normal
> Tags: sync, tests

Reproducer: `OSIS_WORLD_START=17740497786 OSIS_WORLD_SEEDS=1` osis `it` `--ignored promises::promises_hold_of_any_history_plain` with the driver's regrant Interim taken out, failing at world/driver.rs `Step::Share`'s redeem assert: `node 2 granted Write on .. fails to redeem node 0's locator: Err(Network("link: no holder answered"))` (its 75th step; not shrunk).

The shrunk shape this issue first held (gate seed 417567612320, `promises::a_former_admin_granted_again_redeems_the_locator`) passes now and runs by default. Lead: in the earlier trace each side refused the other's Head (code 13: unknown unit, the peer having no proven role) and the connection closed sharing nothing; check whether node 2 heard its removal at all (its older sync proof's Hit refused as not shown, as in issues/regranted-after-removal-reads-nothing.md) and whether node 0 judges node 2's proof again once it grants it (spec/sync-opens.md §2: what a proof claims is re-judged as the verifier comes to hold more).
