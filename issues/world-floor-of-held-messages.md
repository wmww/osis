# The world driver holds back too few messages at some offsets
> Summary: `promises_hold_of_any_history_plain` fails its coverage floor "messages held back and delivered" at some seed offsets, so a gate can fail with nothing wrong in the change.
> Priority: normal
> Tags: tests

Replay: `OSIS_WORLD_START=16730682162 OSIS_WORLD_SEEDS=16 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`: "messages held back and delivered: 5 over 16 seeds, under the floor 16 (1 per 1 seeds)". No seed fails otherwise. Offsets 0 and 88123456789 pass.

Untraced. A floor is meant to be about a quarter of the mean at several offsets (notes/test-harnesses.md, Coverage floors): measure `Reached::released` at a few. If its mean is far below 4 a seed, find what made `Step::Hold` (core/osis/tests/it/world/driver.rs) catch less before moving the floor.
