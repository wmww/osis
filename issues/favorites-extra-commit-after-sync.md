# A sync round after convergence brings one more commit
> Summary: osis-app `sync::concurrent_favorites_converge` fails on main since step 3 (the gate found it passing on the base before 45907c3997): after two nodes of one account converge on favorites, reads and one more hand delivery bring node a a commit minting a thing (`created.0`, `holds.0`) from node b, so "no writes from reads" sees 29 commits for 28. Untraced: either b mints during reads or delivery, or the earlier round left one of b's commits undelivered.
> Priority: normal
> Tags: sync, app, tests

Seen in the step3-review gate. Deterministic (app/tests/it/sync.rs:244). First step: print which side minted the thing and when (before or after the reads), and whether a thing b minted earlier was missing at a after the previous `sync`.
