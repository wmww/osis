# A grantee fails to redeem its granter's locator in the world
> Summary: `promises_hold_of_any_history_plain` seed 950482780056 fails: a node granted write, both online, gets `Network("link: no holder answered")` redeeming its granter's locator. Cause untraced; the property is disabled on this issue.
> Priority: normal
> Tags: sync, tests

Failing assertion (core/osis/tests/it/world/driver.rs:264, from a run): `node 0 granted Write on <thing> fails to redeem node 2's locator: Err(Network("link: no holder answered"))`.

Replay: `OSIS_WORLD_START=950482780056 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (about 10 CPU-s to the failure). Seed 151036865459 fails alike at 15c9d3c82c and 12603791c4 (node 1 granted Write, redeeming node 0's locator, after 72 steps). Seed 675075940052 fails alike at 12603791c4 (node 0 granted Read, redeeming node 1's locator, after 44 steps ending `Share(1, 1, 0, Read)`). Fails at 46d16e444d (the commit putting the property back on) and at 12603791c4, so it predates both the opens-verdict review and the stranded-by change whose gate found it.

Cause: not traced. Leads: issues/redeemable-reads-no-keyset.md (a redeem refused before K's keyset arrives waits for its follow time) and issues/granted-strong-target-unfound.md (a Wants unanswered without an open) both end a redeem or a sync with no holder answering. Once fixed, `#[ignore]` goes back to `"property"`.
