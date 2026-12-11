# A fork party's locator goes unanswered for the other party
> Summary: After admins 0 and 2 remove each other on thing 1 (a fork), node 0 grants node 2 read on thing 0, which node 2 was removed from earlier, and node 2's redeem of node 0's locator of it fails "link: no holder answered".
> Priority: normal
> Tags: sync, tests

Failing: `cargo test -p osis --test it -- --ignored promises::a_fork_party_redeems_the_other_partys_locator` (the world driver's seed 2025, shrunk: `[Mint(0), Share(0, 0, 2, Write), Mint(0), Remove(0, 0, 2), Share(0, 1, 2, Admin), Fork(1, 0, 2), Quiet, Share(0, 0, 2, Read)]`), at world/driver.rs `Step::Share`: "node 2 granted Read on .. fails to redeem node 0's locator: Err(Network("link: no holder answered"))". The fork is needed: the shrinker keeps it. Untraced.

Leads: which connection proofs node 0 judges for node 2 after the fork (spec/sync-opens.md §2: a proof is re-judged as the verifier holds more; a removal on the path ends it), and whether the earlier removal from thing 0 is the same family as issues/regranted-admin-locator-unanswered.md (a regranted former admin losing its way back).

The world driver does not fail a redeem between the two parties of a fork meanwhile (Interim in `driver::play`, `Step::Share`).
