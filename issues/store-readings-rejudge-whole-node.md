# A blind store judges the whole node again per side at every change
> Summary: Where a node keeps a forked thing in a blind store or pending, each change re-derives what every side reads by switching sides, judging everything and rolling back. Cause checked. The fix waits on which sides are kept.
> Priority: normal
> Tags: engine, tests

`Engine::readings_now` takes a trial switch per side of each fork. Its memo read everything the trial read, so any write moves it. A change costs sides times the whole node, where the node's own reading costs what changed. One step with a third fork made 310 derivations and 1,466 judgings of the whole node.

Replay of a slow world: `OSIS_FULL=1 OSIS_WORLD_START=79 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (about 150 CPU-s). Likely the same: seeds 371393660113 and 352987838591.

Fix: keep each side's reading like the node's own, moved by what changed. Which sides exist is the question of issues/store-sides-found.md; keeping every enumerated one would be thrown away, so settle that first. Add a test that counts judgements per delivered write under one, two and three forks.
