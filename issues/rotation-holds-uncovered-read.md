# A departed holder opens the read epoch the mint admin writes under
> Summary: `rotation_holds_large` seed 883771588235: peer 2, holding nothing on thing 1 at the end, opens thing 1's read epoch n2, which peer 0 (its mint admin) encrypts under unblocked; no read rotation of thing 1 is made after peer 3 granted peer 2 admin there. Fails at d59c0e49fa too. Cause untraced; the property is disabled.
> Priority: critical
> Tags: engine, keys, security, tests

Failing assertion (core/engine/src/rotation/tests_property.rs:853): `seed 883771588235: peer 2 (now None) opens Tid(a1Xzg…) Read epoch Epoch { n: 2, … } peer 0 (Admin) encrypts under`.

Replay: `OSIS_ROTATION_START=883771588235 OSIS_ROTATION_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_property::rotation_holds_large` (about 13 s). `rotation_holds_large` is disabled on this issue; `rotation_holds_plain` still runs.

What the history shows (about ten steps): peer 3 (admin on thing 1) grants peer 2 a role on thing 1 (kind 4); peer 2, as admin there, rotates thing 1's sync and write but not read; peer 0 removes peers from things 0 and 2 meanwhile. At the end peer 2 has no role on thing 1, and nothing in the log removes it there, so its role likely went with peer 3's authority (a grant that turned void, or rests on a path cut). Read n2 stays current, no rotation names that departure, and peer 0 does not count n2 as blocked. Guess, unchecked: the departure of a grantee whose grant turned void, or was cut below it, is not one `departures` gives peer 0. First step: print peer 0's `departures(thing 1)` and peer 2's grant writes there at the end.
