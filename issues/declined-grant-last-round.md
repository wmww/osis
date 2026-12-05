# The declined-grant rounds' tenth judges more
> Summary: `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_*` fails: its tenth round alone judges 4 bodies more than rounds 4 and 7 (store blob rows moving, judged unchanged); the series has a period of three and no steady growth. What moves those rows is untraced.
> Priority: normal
> Tags: sync, tests

- Failing (checked, by run): `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_spec_sync_set_3` (growth.rs:887, "read's judgements per round grow with the rounds played: rounds 2-4 514, the last three 518"). Checked by `growth::probe_counts` (`OSIS_GROWTH_ARM=declined`): `read: judged` per round is [174, 180, 152, 182, 180, 152, 182, 180, 152, 186], a period of three, the last round alone 4 above its peers: there `store: blobs` moves wake 19 judgements (11-12 in the others), 8 of them giving the value held (2 elsewhere). Not growth with the rounds by this series; what moves those store blob rows in round 10 is untraced. The counters that do grow per round are issues/many-units-cost.md's (retake, roles walked, KEM key due, grants judged for key access, snapshot carried commits).
