# opens-followup-2
> Summary: A world shrink of a storming seed took an hour on one core.

- `OSIS_WORLD_SHRINK=1` on seed 127 (a storm, 109 steps) ran 218 candidates one after another, each to the storm cap: 55 minutes of wall for one script, the session waiting on it to decide an Interim. A storm candidate could stop at a lower cap while shrinking, or candidates of one sweep could run side by side (the hold has 16 cores and the shrink uses one, so it also yields the lock and is slowed by whatever takes it).
- Two shrinks chained in one shell loop (`for seed in ..; do tools/heavy .. cargo test ..; done`) build the second when the first ends, from the tree as it is then: no source edit was safe for that hour. Start each from its own built binary.
