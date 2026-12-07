# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight

- Resource budget (notes/resource-budget-design.md; issues/resource-limits.md, priority low): parked after three reviews, each finding a design break (latest: slow honest links never complete once stored holdings fill the room; share solving not in proportion to change; capture through slots). Its shape (fair shares over a payer tree plus step slots) may be too intricate: restart from a simpler principle before another revision. Buildable alone if wanted: resumable listings and filters, the handshake client key.
- `davit-move-kept`: move to kept unread logs, and Lost access drops secrets only after (issues/move-to-kept-logs-nothing.md).

## Pending
- `wt` 0.7.0 (reasonable-rust-builds, wmww/agent-skills c8a46db) has the five fixes; installed at user scope, but sessions started before it (and their agents) still run 0.6.1 from PATH. `.claude/wt-mark` already exits early in core/test/fuzz (needed by 0.7.0). Once every running session uses 0.7.0 (a fresh coordinator session), drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a: wt does it since 0.6.1); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

- `davit-stub-claim`: a role given later through a held holder never opens a stub (issues/stub-holder-claim-untested.md).
- Local branch `davit-move-kept-wip` (unlanded): Lost access waiting for the move-to-kept log; useful only once Tess answers who logs the move (issues/move-to-kept-logs-nothing.md). Delete if the answer makes it moot.


- `davit-conv-rows`: convergence piece 2 (rows and re-judgement), building Tess's open purge and row-cost questions as recommended (a fallen purge's data fetched back; the per-entry row accepted), isolated to change if she decides otherwise. tools/spec_remap.py stays until the fork and convergence sections land.
- `davit-reader-boxing`: model (then maybe build) reader boxing and the Stranded relay for left-out holders; junk sections, deposit budget and ended links if cheap (issues/waits-on-a-designated-node.md verdicts).

- `davit-snapshot-2-review`: review and gate of snapshot piece 2 (memo views); adversarial view-vs-recompute harness. Piece 3 (persistent index state) next.

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
