# rotation_holds: a node opens an epoch made by a rotator that saw it depart
> Summary: osis-engine `rotation::tests_property::rotation_holds_large` fails at seed 576175182689: peer 4, lowered to sync, opens a read epoch made by a rotator that saw it depart. Fails on main since at least 5c4925ce43; cause not traced.
> Priority: normal
> Tags: engine, security, tests

- Replay: `OSIS_ROTATION_START=576175182689 OSIS_ROTATION_SEEDS=1 cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_property::rotation_holds_large`.
- Panic: `peer 4 (now Some(Sync)) opens Tid(..) Read epoch .., made by a rotator that saw it depart (first held at step Some(31))`.
- A removed reader holding a secret of an epoch rotated to leave it out is a leak (spec/keys.md §15 Lost access); find whether the rotator or the opener is wrong before anything else.
