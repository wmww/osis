# A former admin granted again never redeems the locator
> Summary: A node that held admin on T, lowered to sync and removed, is granted write again: its redeem of the granter's locator ends "link: no holder answered". It dials the granter and wants T; the granter answers `Found` but each side refuses the other's `Head` (code 13) and the connection closes sharing nothing. Untraced. Latent while the world driver grants no admin (`FORKS` off).
> Priority: normal
> Tags: sync, tests

Reproducer: osis `it` `promises::a_former_admin_granted_again_redeems_the_locator` (ignored on this issue), failing at world/driver.rs `Step::Share`'s redeem assert: `node 0 granted Write on .. fails to redeem node 2's locator: Err(Network("link: no holder answered"))`. Shrunk from gate seed 417567612320 (forks in the driver): `driver::replay(417567612320, 3, &[Mint(2), Share(2, 0, 0, Write), Lower(2, 0, 0), Quiet, Share(2, 0, 0, Admin), Lower(2, 0, 0), Remove(2, 0, 0), Mint(2), Share(2, 1, 1, Admin), Share(2, 0, 0, Write)])`.

The same family without admin (a regranted node losing its way back) is fixed: lost access keeps own invalid parts, a removed node dials its locator's peers while its strong wants the target, and following a link or locator anew redials a quiet peer. Lead: which claim keys node 0 shows at T's head after a removal that rotated past every epoch it held, and why the Head of the granter's thing is refused (spec/sync-opens.md §4).
