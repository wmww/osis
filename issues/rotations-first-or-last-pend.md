# A role-first node pends one more commit than a content-first node
> Summary: engine `order::rotations_first_or_last_read_alike_plain` fails at seed 978910938763 (`RecordOnly` emphasis): over one held set, the node taking role commits first pends commit `b39ddb2262aa05b4..` that the node taking content first does not. Arrival order decides a pend: a determinism break. Cause untraced. The property is disabled on this issue.
> Priority: normal
> Tags: engine, tests

Found by a gate's random offset (978910938759). Fails on main with osis-perm's walk as it was before the void-together fix, and with the engine as it was before role inputs piece 3 (af2e6b0f0f), so neither caused it.

Replay: `OSIS_ORDER_SEED=978910938763 OSIS_ORDER_LEN=60 cargo test -p osis-engine --test it -- --ignored --exact order::rotations_first_or_last_read_alike_plain` (about 40 s after the build).

Failing assertion (core/engine/tests/it/order.rs:3777): `1 histories read by arrival order: seed 978910938763, RecordOnly ...: held [0, 1, ..., 84]: content first pends {23 commits}, roles first {the same 23 and b39ddb2262aa05b4..}`.

Spec: spec/overview.md Determinism (pending is a function of the held commits); which of the two readings is right is untraced. Start from what `b39ddb2262aa05b4..` is (its parts, the epoch it names) and which wait (`apply::atomic::wait_again`, `apply::epoch_waits`) holds it at the role-first node only.

Disabled: `order::rotations_first_or_last_read_alike_plain`.
