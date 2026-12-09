# A newcomer after compaction lacks W's boxes in the engine harness
> Summary: osis-engine `rotation::tests_carried::rotation_judged_alike_by_a_node_joining_after_compaction_plain` fails at seed 1 ("the newcomer holds W's boxes") since 48274b612c (the engine harness sends certificates only where sync gives them); passes at its parent.
> Priority: normal
> Tags: engine, tests

- Deterministic (seeds 0..8): `cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_carried::rotation_judged_alike_by_a_node_joining_after_compaction_plain`.
- Unknown yet: whether `newcomer`'s packages (`tests_carried.rs`) miss a route the harness change named (wants, records, keys), or the engine fails to hand the newcomer W's rotation.
