# order::held_set_decides_plain fails and hangs at some seeds on main
> Summary: On main since build steps 2a-2b, osis-engine `order::held_set_decides_plain` fails at about 4 of 80 seeds (letting go of role commits giving nothing moves a `roles.0` read; held-model differs on a commit's validity) and hangs at one inside `rejudge_all` (a re-judge that never settles, as issues/keyset-placing-pends.md's placing cycle); a gate selecting it can hang there.
> Priority: normal
> Tags: engine, tests

Seen at offset 100902736118 (a gate's), each alike on origin/main and with the epochs review's fixes:
- `OSIS_ORDER_SEED=100902736133 OSIS_ORDER_LEN=60` (also 100902736160, 100902736167): "letting go of role commits giving nothing (N) moved a read: <tid> roles.0".
- `OSIS_ORDER_SEED=100902736157 OSIS_ORDER_LEN=60`: "held-model differs: validity of commit".
- `OSIS_ORDER_START=100902736124 OSIS_ORDER_SEEDS=1`: over an hour at one core; a profile shows `rejudge_all` → `rejudge_once` → `rebuild` / `keys::rebuild_keysets` / `revalidated` without end. A seed of a property that never reaches `testenv::checkpoint` is never stopped by `OSIS_SEED_TIMEOUT_SECS`, so the gate's property stage waits for good (stopped by hand there).

Causes untraced. An engine step must never loop: the hang is a bug, not a slow seed (compare issues/order-plain-seed-10-slow.md).
