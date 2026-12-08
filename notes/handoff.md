# Handoff
> Summary: For the next coordinator: what is in flight, what waits on Tess, what comes next. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## State
Running again since Tess's return.

## In flight
- `davit-deferred-writes`: write-epoch cases eliminated structurally (rotate-first when no current epoch; no read secret = not held; keyless-path blocked writer refused, low issue); header always the sealing epoch; unblocks fork piece 4.
- `davit-snapshot-3b`: rest of snapshot piece 3 (growing map values, persistent Timeline).
- `davit-conv-wants-review`: review and gate of convergence part 2a (let-go refetch, take_wakes deleted). Left: one want per commit, take_redeliver, Removed spec clauses.
- `davit-spec-dense`: spec density pass (one rule per bullet in the dense sections; prose only; a reviewer follows).
- Snapshot piece 3: indexes on imbl, flattened maps, reviewed and landed (7d3b117572). Left for piece 3: growing map values, persistent `osis_perm::Timeline`, then delete remote `davit-snapshot-reads`.
- Convergence piece 2 engine half, part 1: reviewed and landed (891ee1c897). Left: one want per commit, take_redeliver, take_wakes, let-go forget, Removed spec clauses; issues/stale-role-entries-while-wants-unanswered.md.

## Landed this session, reviewed
- Reader boxing and its limit 3: reviewed and landed (1ee63f0b91); `D0_relay_live` and `D0_hostile_out_seal` pass. Left in issues/waits-on-a-designated-node.md Next: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link.
- Snapshot piece 3, first half: reviewed and landed (e5a5f7ac7f). Left for piece 3: flattening, growing map values, persistent `osis_perm::Timeline` (the maps are `imbl`'s now, davit-imbl). Delete remote `davit-snapshot-reads` once piece 3 is done.
- Convergence piece 2 streams half: reviewed and landed (0d4ca06592, test 41004d6b3d: a row-only entry is told not held, so held elsewhere never counts it). New issues: class-change-keeps-old-class-position, first-sync-lost-mid-fetch.

## Next, in order
1. Convergence piece 2, engine half (notes/convergence-design.md Build order 2): one want per commit replacing the per-cause missing-again paths, `take_redeliver`, the cover index, the missing set's forgetting, the remaining Removed spec clauses. Purge: a fallen purge's data is fetched back from any holder; with none it stays gone (Tess). Then piece 3 (inputs first).
2. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer.
3. Forks (go given: stores every side never narrowed, grant across sides role without keys, header accepted; notes/forks-principle.md Choices made): notes/forks-principle.md Build plan pieces 4-6 (pieces 1-2 done; piece 3, the write-epoch header, landed by davit-forks-header, awaiting review). Then rewrite spec/validity.md §5 and drop tools/spec_remap.py after the fork and convergence sections are rewritten.
4. Designated-node faces still to model: tip add, overlooked holder, deposit eviction, ended link (issues/waits-on-a-designated-node.md).

## Waiting on Tess
1. Small: large deletes/moves refused whole (keep, recommended); the resource budget is parked after three breaking reviews (restart simpler; a Fable agent was offered).
- Every other question is an issue tagged `tess-call`.

## Pending
- notes/complaints/davit-snapshot-3-review.md (not yet handled): a `--base` gate of a job already on main should also replay a NEW failure on origin/main, so another job's regression isn't blamed on it.
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
