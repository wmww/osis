# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-conv-units`: convergence build piece 1 (units by thing). Design ready: notes/convergence-design.md Build order; its three questions to Tess (purge finality, replacer purge, per-entry rows) asked; pieces 2+ start after.
- `davit-forks-adversary2`: second adversarial review of the revised fork proposal (three outside rules). If it finds problems, Tess allows a Fable agent for the design fixes (design only).
- `davit-notes-engine`: large engine, keys, retention and test notes consolidated and cut.
- `davit-cleanup`: claim-key cache bounded by live state (issues/claim-key-cache-outlives-unit.md), then a code-volume cleanup outside forks and sync refetch.

## Pending
- `wt` 0.7.0 (reasonable-rust-builds, wmww/agent-skills c8a46db) has the five fixes; installed at user scope, but sessions started before it (and their agents) still run 0.6.1 from PATH. `.claude/wt-mark` already exits early in core/test/fuzz (needed by 0.7.0). Once every running session uses 0.7.0 (a fresh coordinator session), drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a: wt does it since 0.6.1); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
