# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess, what comes next. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## State
Winding down at Tess's request: running jobs finish and get their reviews; nothing new starts until she checks in.

## In flight (each gets its reviewer when it lands)
- `davit-stub-claim-review`: review and gate of 88500acbfe (a stub followed for Head and claims; re-ask Head on holder change; forget place when class rises from stub).
- `davit-reader-boxing-build`: reader boxing and the Stranded relay as modelled (23bbee6f0f; the two limits on reader boxes are rule shape, decided by Davit).
- `davit-snapshot-3`: snapshot reads piece 3 (persistent index state on imbl; journals and undo log deleted; memory per commit measured). Delete remote branch `davit-snapshot-reads` once it lands.
- `davit-conv-rows-review`: streams half reviewed and landed (0d4ca06592); follow-up running: a row-only entry must be told not held (event 4) so held-elsewhere never counts a body the peer lacks. New issues: class-change-keeps-old-class-position, first-sync-lost-mid-fetch.

## Next, in order
1. Convergence piece 2, engine half (notes/convergence-design.md Build order 2): one want per commit replacing the per-cause missing-again paths, `take_redeliver`, `take_wakes`, the let-go forget, the cover index, the missing set's forgetting, the remaining Removed spec clauses. Tess's purge question built as recommended (a fallen purge's data fetched back), isolated. Then piece 3 (inputs first).
2. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer.
3. Forks, once Tess says go: notes/forks-principle.md Build plan pieces 3-6 (piece 1: delete `ForkFilter.tla`, notes/forks-design.md is gone with its branch; piece 2 is built and reviewed). Then rewrite spec/validity.md §5 and drop tools/spec_remap.py after the fork and convergence sections are rewritten.
4. Designated-node faces still to model: tip add, overlooked holder, deposit eviction, ended link (issues/waits-on-a-designated-node.md).

## Waiting on Tess
1. Forks go (notes/forks-principle.md, For Tess): stores serve every side until the owner chooses (recommended); a grant across sides gives its role but no keys (recommended); accept the ~40-byte write-epoch header.
2. Purge finality (notes/convergence-design.md Q1/Q2): fallen purge's data fetched back (recommended; being built as such).
3. Who logs a move to kept unread (issues/move-to-kept-logs-nothing.md). Local branch `davit-move-kept-wip` holds an unlanded ordering; delete it if the answer makes it moot.
4. issues/waits-on-a-designated-node.md: waits on a role allowed where the act needs it (recommended yes); purge at another bag's stores weakens "Deleted stays deleted" (recommended).
5. Small: large deletes/moves refused whole (keep, recommended); the resource budget is parked after three breaking reviews (restart simpler; a Fable agent was offered).
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
