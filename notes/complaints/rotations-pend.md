# rotations-pend
> Summary: The gate waited about 20 minutes on the heavy lock held by a `tools/mutate.py --run-bins` run past its limit; a brief named a worktree path where `tools/claim` takes a branch.

- The gate sat in `heavy: waiting for /run/user/1003/osis-gate.lock` from 20:37 while test-arch-edit's mutate run held it "35 min, past its limit". Nothing stops or flags a heavy run past its limit to its owner; a hard cap or a message to the holder would have saved the wait.
- The brief said ".worktrees/wt1 is claimed for your review"; `tools/claim wt1` made a new branch `wt1` in a fresh worktree instead of refusing. A claim of a name that is a worktree directory, not a branch, should say so.
