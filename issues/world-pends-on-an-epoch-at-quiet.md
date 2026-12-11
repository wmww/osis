# A commit pends on an epoch at quiet in the world driver
> Summary: The world driver's seed 73 (outside the default 16 seeds, inside `OSIS_FULL`'s 160) fails `nothing_pends` at 0894d30ba4: node 1 holds a commit pending `Epoch(..)` at quiet, not on a fork's other side. Untraced.
> Priority: normal
> Tags: engine, keys, tests

Failing: core/osis/tests/it/world/check.rs:129 `node 1 pends at quiet: [(CommitId(297fa7c8f13d01d3..), Epoch(Tid(huLwcgBAVs1BFVte6PuJ), Epoch { n: 4, .. }))]`, after 73 steps (Mint, Lose, writes, `Device(1, _, Unsynced)` faults among them). Replay: `OSIS_WORLD_START=73 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (about 25 CPU-s); shrink with `OSIS_WORLD_SHRINK=1`.

Cause: not traced. A write waiting on an epoch whose rotation commit the node never takes is the shape of issues/rotations-first-or-last-pends.md (arrival order deciding what pends) and of the epoch rules the epoch simplification rewrites (spec/keys.md §9); shrink first and check which. Direction: a focused test of the shrunk history, then the fix where the rule is.
