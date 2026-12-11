# Superseded rotation commits never drop as covered in tests
> Summary: spec/history.md §4 Kept for keys lets a node drop a superseded rotation commit's `keys.0` and `secrets.0` deltas once covered and no held write names its epoch, but in `rotation::tests_forks::a_write_two_rotations_back_keeps_its_epochs_rotation_commit` neither e0's nor e1's rotation commit drops (both covered by Carol's `keys.0` and `secrets.0` snapshots, past `ROLE_KEEP`), so the write clause of `retention::rotation_keeps` is reached by no test.
> Priority: normal
> Tags: engine, tests

Cause untraced. Seen: `Engine::covered_drops` returns nothing for either commit; `held_body_ids(y, keys.0)` still holds e1's, whose epoch no write names. Either something else keeps every role commit (a role commit giving something is kept whole, spec/validity.md §4 What gives), or the snapshots do not cover them.

Why it matters: without drops, rotation commits pile up per rotation (notes/growth.md row 1e assumes they go), and the retention that makes one-door intake live (spec/keys.md §9 Taken in for writes) is untested. Direction: trace which rule keeps e1's commit; if it is meant, Kept for keys and the growth row say so; if not, fix it, and the test above then fails with the write clause off (check with `tools/mutate.py`).
