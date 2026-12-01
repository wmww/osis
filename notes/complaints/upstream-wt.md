# Fixes wanted upstream in `wt`
> Summary: Five fixes for the `wt` script (reasonable-rust-builds plugin, wmww/agent-skills) for Tess to forward; tools/claim and notes/build.md work around them meanwhile.

- **Release: detach before pruning.** `release` prunes the target (1-4 min) with the branch still checked out, so a claim of that branch elsewhere fails "already used by worktree" meanwhile.
- **Claim of an existing local branch drops the base silently.** `wt claim <branch> <base>` checks out a stale local `<branch>`; warn or refuse when it neither is nor contains `<base>`.
- **Nightly cargo's build-dir layout is never pruned** (`<profile>/build/<pkg>/<hash>/fingerprint`; osis's `core/test/fuzz/target`).
- **Claim switches a free tree that has a branch checked out**: treat a non-empty `git branch --show-current` as busy.
- **Markers without a worktree** in `.git/wt-claims/` are never listed or trimmed, and their number is skipped for good.
