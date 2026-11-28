# Rotation property: a write fails NotHeld
> Summary: `rotation::tests_property::rotation_holds_large_spec_crypto_4` at seed 587438774441 panics on `NotHeld` (a step's write unwrapped), failing on main; not diagnosed.
> Priority: normal
> Tags: engine, crypto, tests

Replay: `OSIS_ROTATION_START=587438774441 OSIS_ROTATION_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_property::rotation_holds_large_spec_crypto_4` (an unwrapped `NotHeld` error). First: whether the history's step should have been skipped (the writer holds nothing of the thing) or the engine dropped what it should hold.
