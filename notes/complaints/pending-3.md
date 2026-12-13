# pending-3
> Summary: The full world sweep as notes/testing.md splits it (two halves of 80 seeds) passed the `heavy` wall limit under load and was stopped for a gate.

- notes/testing.md (By hand) says run the world driver's 160 seeds as two 80-seed `tools/heavy` runs; at load 8 the first took 603 s wall (limit 598) and was stopped for a waiting gate, its seeds lost. Three runs of 40, 60, 60 seeds passed (229 to 494 s). Splitting into thirds or quarters there, or a `--limit` sized for it, would have saved a rerun.
