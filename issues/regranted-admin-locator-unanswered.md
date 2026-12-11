# A former admin granted again never redeems the locator
> Summary: A node lowered to sync and removed from T (one that held admin, or only write) is granted write again: its redeem of the granter's locator ends "link: no holder answered". It dials the granter and wants T; the granter answers `Found` but each side refuses the other's `Head` (code 13) and the connection closes sharing nothing. Untraced. The world driver grants no node removed or lowered on a thing again (Interim).
> Priority: normal
> Tags: sync, tests

Reproducer: osis `it` `promises::a_former_admin_granted_again_redeems_the_locator` (ignored on this issue), failing at world/driver.rs `Step::Share`'s redeem assert: `node 0 granted Write on .. fails to redeem node 2's locator: Err(Network("link: no holder answered"))`. Shrunk from gate seed 417567612320 (forks in the driver): `driver::replay(417567612320, 3, &[Mint(2), Share(2, 0, 0, Write), Lower(2, 0, 0), Quiet, Share(2, 0, 0, Admin), Lower(2, 0, 0), Remove(2, 0, 0), Mint(2), Share(2, 1, 1, Admin), Share(2, 0, 0, Write)])`.

Without admin, gate seed 17740497786 (`OSIS_WORLD_START=17740497786 OSIS_WORLD_SEEDS=1`, osis `it` `--ignored promises::promises_hold_of_any_history_plain` without the driver's Interim) fails the same assert: node 2, given write, sync, read and write on T over time, lowered and removed, is granted write again (`Share(0, 0, 2, Write)`, its 75th step; not shrunk). Whether it is this cause is unchecked.

The Interim covers every node removed or lowered, not only one lowered to sync and then removed: narrowed to those, seed 91000245 fails the same assert (node 0 given write, lowered to sync by a grant, removed, granted write, removed again and granted write).

Fixed of that family (a regranted node losing its way back): lost access keeps own invalid parts, a removed node dials its locator's peers while its strong wants the target, and following a link or locator anew redials a quiet peer. Lead: which claim keys node 0 shows at T's head after a removal that rotated past every epoch it held, and why the Head of the granter's thing is refused (spec/sync-opens.md §4).
