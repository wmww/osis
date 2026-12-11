# regrant-3
> Summary: A claimed worktree kept a stale untracked notes/testing-map.md that failed policy; two agents ran the full driver sweep at once.

- `tools/claim` handed over .worktrees/wt1 with an untracked notes/testing-map.md from an earlier task (the map is untracked since 67ea11ba37). Policy reads the disk, so the first gate failed with 508 dead-name violations naming a file the branch never touched. A claim that cleans untracked files (or policy skipping untracked ones) would have saved a gate.
- promises-upkeep ran the same `OSIS_FULL=1` driver sweep beside mine and filed seed 73 as its own issue (issues/world-pends-on-an-epoch-at-quiet.md), which this task's shrink then showed was the regrant-on-a-fork class. One owner per sweep in the brief would avoid the double hold and the duplicate issue.
