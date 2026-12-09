# A stub-fed node lacks O's newest keysets after a send without O's role commits
> Summary: `rotation::tests_members::carried_lowerings_on_a_far_thing_stay` fails at seed 0 since the history lost its forgetting step (its seeds moved): after "lower 3, lower A, grant 3, send 1->4 without O's role commits", peer 4 has a body naming O's epoch-3 keysets (sync, read, write) but holds none of them. The same history fails on the code before the peer budget's deletion (checked), so the cause predates it; not traced.
> Priority: normal
> Tags: engine, keys, tests

Repro: `cargo test -p osis-engine --lib -- rotation::tests_members::carried_lowerings_on_a_far_thing_stay` (seed 0; seeds 1 and 2 pass). Assertion, core/engine/src/rotation/tests_members.rs `carried_on_a_far_thing_history`'s `check`: "seed 0: after [\"lower 3\", \"lower A\", \"grant 3\", \"send 1->4 without O's role commits\"], peer 4 lacks what keysets name: [(O, Sync, Epoch { n: 3, .. }), (O, Read, ..), (O, Write, ..)]".

The history: X (peer 1) lowers writer 3 on A, lowers A on O (rotating O, its keysets carrying the lowering on A), grants writer 3 again, then sends peer 4 all it holds but O's role commits; peer 4 holds O's keysets by T's certificates alone. Checked: with the history's old action mix (a no-op in place of the deleted "release" action) seed 0 passes; with the new mix and the engine as it was before the deletion, seed 0 fails the same way. Whether the oracle (`keysets_unheld`) or peer 4 is wrong is open: a send skipping O's role commits may leave the certificate copies of O's newest rotation unsent too.
