# The declined-grant rounds judge more at some rounds
> Summary: `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_*` fails: its tenth round judges 2 to 6 bodies more than rounds 4 and 7 (by the draws), so the last three rounds outweigh rounds 2-4. Past ten rounds the bumps come at rounds 13 and 22, larger, not every round: what moves the store blob rows they re-judge is untraced.
> Priority: normal
> Tags: sync, tests

- Failing (checked, by run): growth.rs:885, "declined: read's judgements per round grow with the rounds played: rounds 2-4 514, the last three 518". `read: judged` per round has a period of three (the account's `holds.0` compaction cadence, guessed from `read::a_new_unit_judges_nothing_again_under_the_others`, which shows the same period): [174, 180, 152, 182, 180, 152, 182, 180, 152, 186].
- Not luck (checked, by a throwaway longer run and `OSIS_SYNC_SALT=1..7`): round 10 is above its peers at every salt but 6 (184 to 188 against 182). At 19 and 22 rounds: round 10 is 184, round 13 182 or 186, round 22 188 or 192, every other round of its phase 182; 19 rounds pass. Bumps at growing intervals and of growing size look like a store table reorganizing (a page split moving rows nobody changed), unchecked. Earlier probe (`growth::probe_counts`, `OSIS_GROWTH_ARM=declined`): in round 10, `store: blobs` moves wake 19 judgements (11-12 in the others), 8 of them giving the value held (2 elsewhere).
- The counters that do grow per round are issues/many-units-cost.md's (retake, roles walked, grants judged for key access, snapshot carried commits).
