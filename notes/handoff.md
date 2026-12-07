# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-untested2`: untested-rules sweep of base, crdt, transport, store pager.
- `davit-void-cause`: fix the regression from causes as names (a cause later judged void is dropped and waited for forever; issues/role-commit-let-go-needed.md). Fork piece 2 is otherwise complete and reviewed. The fork proposal (notes/forks-principle.md) is with Tess; pieces 3+ wait on her go.
- `davit-ends-gate`: gate over readable ends (53b6a9d6e2, landed ungated) and the growth test made robust to periodic stamp cleanup.
- `davit-silent-peer`: one rule bounding every wait on a peer that never answers pushes (issues/silent-peer-holds-waits.md). Move-to-kept (issues/move-to-kept-logs-nothing.md): sound form is "the move logs, Lost access drops secrets only after", not built.

## Pending
- `wt` 0.7.0 (reasonable-rust-builds, wmww/agent-skills c8a46db) has the five fixes; installed at user scope, but sessions started before it (and their agents) still run 0.6.1 from PATH. `.claude/wt-mark` already exits early in core/test/fuzz (needed by 0.7.0). Once every running session uses 0.7.0 (a fresh coordinator session), drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a: wt does it since 0.6.1); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
