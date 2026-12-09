# davit-budget-removal
> Summary: The harness's worktree isolation refuses git in the tree `tools/claim` hands out, so a worker spawned with isolation cannot follow notes/agents/worker.md Setup.

The worker was spawned in a harness worktree (`.claude/worktrees/agent-*`) that refuses any git command run elsewhere. `tools/claim` gave `.worktrees/wt1`, where every git call was refused; the claim had to be released and the work done in the harness tree, on a cold target (first engine build about 9 minutes). Fix: spawn workers without worktree isolation, or have `tools/claim` accept the harness tree.
