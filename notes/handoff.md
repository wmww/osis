# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-spec-terms-review`: review of term splits and the sync-opens rewrite (dd11c35abf; cleanup).
- `davit-forks-stores2`: fork piece 5 (stores judge by every side via trial_side). Piece 6 reviewed and landed (3b9985168c).
- `davit-conv-finish-review`: review of drop_stands (one rule for every drop), bad parts judged while their epoch waits, take_redeliver deleted. Left in piece 2: the setting as a drop input, a keyset wanting its carried lowerings; then piece 3.
- `davit-harness4`: the engine harness gives certificates only where sync would (workflow).

## Next, in order
1. Forks: piece 5 (stores judge by every side, via the trial switch), then rewrite spec/validity.md §5 to the built design and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan).
2. Convergence: the rest of piece 2 (the setting as a drop input, carried lowerings, the per-cause spec clauses left: notes/convergence-design.md Build order), then piece 3 (inputs first). notes/convergence-design.md.
3. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer. Check notes/engine.md's "a read never judges at a time before the writer's" against the design (a read can after the wall clock goes back).
4. Order property: one let-go/sides seed and "missed by the wakes" seeds left (issues/order-plain-fails-on-main.md); refused dispute writes (issues/refused-dispute-write-not-pulled.md).
5. Designated-node faces: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).

6. Cleanup (next free slot): reword about 325 uses of "thief"/"stolen" as removed admin or hostile writer (notes/terms.md), and find other examples promoted into pervasive references (CLAUDE.md: do not promote examples to definitions) — scenario words, app examples, named characters used as concepts in spec, notes, issues, code and models; reword to model concepts; dead_words entries.

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
