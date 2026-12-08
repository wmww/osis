# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-spec-readthrough2`: second spec read-through after the last two days' rule changes (cleanup).
- `davit-forks-switch`: fork piece 6 (a choice as one input move; parts applied before a switch re-judge) plus the trial-switch-per-side primitive piece 5 uses (issues/store-sides-reading.md, option 1).
- `davit-content-first-review`: review of e87883fc82 (a covered-dropped part refetched when its epoch starts waiting) and the guessed invalid/purged case.
- `davit-harness4`: the engine harness gives certificates only where sync would (workflow).

## Next, in order
1. Forks: piece 5 (stores judge by every side, via the trial switch), then rewrite spec/validity.md §5 to the built design and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan).
2. Convergence: the rest of piece 2 (one want per commit replacing the per-cause missing-again sites, `take_redeliver`, the remaining Removed spec clauses), then piece 3 (inputs first). notes/convergence-design.md.
3. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer. Check notes/engine.md's "a read never judges at a time before the writer's" against the design (a read can after the wall clock goes back).
4. Order property: one let-go/sides seed and "missed by the wakes" seeds left (issues/order-plain-fails-on-main.md); refused dispute writes (issues/refused-dispute-write-not-pulled.md).
5. Designated-node faces: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).

## Waiting on Tess
- issues/dispute-writes-kept-uncharged.md: a removed admin's flood of backdated role commits is kept uncharged. Options: charge by the settled walk (weakens Convergence and "malicious readers only waste storage"), an exact charge (one walk per dropped commit), or leave it open (letting go is deleted; the keep rule only charges).
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
