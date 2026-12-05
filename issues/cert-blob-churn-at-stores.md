# Read's judgements per round grow in the declined-grant rounds
> Summary: `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_*` fails: read judges a few more bodies per round in the last three rounds than in rounds 2-4 (since a bag's writers delete at its stores). Not traced.
> Priority: critical
> Tags: sync, tests

- Failing (checked, by run): `growth::a_declined_grant_returns_storage_to_a_fresh_worlds_spec_sync_set_3` (growth.rs:887, "read's judgements per round grow with the rounds played: rounds 2-4 514, the last three 518"). `growth::probe_counts` with `OSIS_GROWTH_ARM=declined` lists the counters that grow.
