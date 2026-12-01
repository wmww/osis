# purge_by_id reads differ forgetting or not
> Summary: Purging by ID reads differently at a node that forgot the purged commits and one that did not: osis-engine `retention::tests_carried::purge_by_id_reads_alike_forgotten_or_not_plain_spec_commits_5` at seed 679952827408, step 8, node 0 reads x:b.0 as Some(Int(5)) forgetting, None not. Cause not studied. The same test's coverage floor ("purges through a name") fails at some 8-seed offsets because its generator does not purge through a name in every seed.
> Priority: normal
> Tags: retention, tests

Replay: `OSIS_PURGE_BY_ID_START=679952827408 OSIS_PURGE_BY_ID_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact retention::tests_carried::purge_by_id_reads_alike_forgotten_or_not_plain_spec_commits_5`. Listed in tools/known_failures.txt (rate). Fix with a hand-written reproducer (notes/principles.md, Never pin a seed).

The floor: at 8 seeds from 347698118767 it counts 0 purges through a name, from 532945376426 it counts 1 (floor 2). Make the generator purge through a name in every seed meant to cover it, or count what every seed does (notes/principles.md, Every check runs at every size).
