# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-convergence-adversary`: adversarial review of notes/convergence-design.md (standing judgements re-judged on input change; rows for every entry shown).
- `davit-forks-revise`: fork proposal revised for its adversarial findings (one general naming rule; excluded kept as pending), remodelled; a second adversarial review follows.
- `davit-spec-history-review`: review and gate of spec piece 4 (history.md; ~370 citations placed by keyword, sampled).
- `davit-testopt2`: the flaky cli watch test fixed, then the next gate costs (base and crdt changes near the limit).

## Pending
- `wt` 0.7.0 (reasonable-rust-builds, wmww/agent-skills c8a46db) has the five fixes; installed at user scope, but sessions started before it (and their agents) still run 0.6.1 from PATH. `.claude/wt-mark` already exits early in core/test/fuzz (needed by 0.7.0). Once every running session uses 0.7.0 (a fresh coordinator session), drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a: wt does it since 0.6.1); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
