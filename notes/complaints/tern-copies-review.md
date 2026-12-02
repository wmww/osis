# tern-copies review
> Summary: tools/claim refused a branch a worker left claimed for its reviewer.

`tools/claim tern-copies` failed with "already used by worktree at wt3 ... a `wt release` of that worktree is still pruning", though no release ran: the worker left wt3 claimed for the reviewer (notes/agents/worker.md, Landing), as intended. Its docstring says it finds the worktree holding the branch. I worked in wt3 by hand. Fix: claim should hand back the holding worktree when its holder landed and left it for review.
