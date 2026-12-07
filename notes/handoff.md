# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight

- `davit-snapshot-revise`: snapshot reads design revised for its review (cutoff rows, the clock, stamp-keyed caches, tracked reads, unbounded map values). Probe branch `davit-snapshot-reads` (not for landing).
- Resource budget (notes/resource-budget-design.md; issues/resource-limits.md, priority low): parked after three reviews, each finding a design break (latest: slow honest links never complete once stored holdings fill the room; share solving not in proportion to change; capture through slots). Its shape (fair shares over a payer tree plus step slots) may be too intricate: restart from a simpler principle before another revision. Buildable alone if wanted: resumable listings and filters, the handshake client key.
- `davit-move-kept`: move to kept unread logs, and Lost access drops secrets only after (issues/move-to-kept-logs-nothing.md).

## Pending
- `wt` 0.7.0 (reasonable-rust-builds, wmww/agent-skills c8a46db) has the five fixes; installed at user scope, but sessions started before it (and their agents) still run 0.6.1 from PATH. `.claude/wt-mark` already exits early in core/test/fuzz (needed by 0.7.0). Once every running session uses 0.7.0 (a fresh coordinator session), drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a: wt does it since 0.6.1); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

- `davit-testopt4`: gate and suite costs re-measured after this session's new tests; drift brought back.
- Local branch `davit-move-kept-wip` (unlanded): Lost access waiting for the move-to-kept log; useful only once Tess answers who logs the move (issues/move-to-kept-logs-nothing.md). Delete if the answer makes it moot.

- `davit-spec-sync-review`: old-against-new review of spec piece 7 (sync files; sync-hostile folded).

- `davit-group-write`: a node's write through a group refused though role_on reports write (issues/write-through-group-refused.md).
- Owed: a reviewer for `davit-removal-reach` (cf594e1d6a: D4 is spec/sync-judgement.md §2 Logging certificates; held-model logs by default; worktree claimed).

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
