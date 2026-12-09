# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-gate5-review`: review of the gate5 test cuts (ba7ff5b383, 53e139f5db); settle issues/late-copy-wake-untested.md (workflow). Gate cost is in issues/test-time.md: properties grew, not default tests. Left from terms: ~330 `signer` identifiers, files listed in tools/policy.py DEAD_WORDS_OK, the `sync.0` row.
- `davit-forks-stores-review`: review of fork piece 5 (e78bb8d121): trace store-reader-unserved (6/40 seeds), judge store-other-side-role-entries, deposit leak, SIDES_MAX.
- `davit-conv2-tail`: the rest of convergence piece 2 (the setting as a drop input, a keyset wanting its carried lowerings, the per-cause spec clauses); then piece 3. The freed-chunk delete is landed and reviewed (14071411c1).
- `davit-rotation-leak`: tracing issues/rotation-holds-departed-rotator-epoch.md (a node opens an epoch rotated to shut it out; security). The harness review landed (6b4c796c1c).

## Next, in order
1. Forks: piece 5 (stores judge by every side, via the trial switch), then rewrite spec/validity.md §5 to the built design and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan).
2. Convergence design study (next forward slot): verdict inputs are listed by hand (`apply::waits::wakes_of` per reason), so a missed input is a silent divergence (the "missed by the wakes" order class, the record blob judged before its entry). Study deriving re-judgement from the reads a memo records (`osis_base::memo`), modelled against those faces. Also give Tess options for forgetting past the budget, which breaks "a verdict is a function of the held set" (issues/refused-dispute-write-not-pulled.md).
3. Convergence: the rest of piece 2 (the setting as a drop input, carried lowerings, the per-cause spec clauses left: notes/convergence-design.md Build order), then piece 3 (inputs first). notes/convergence-design.md.
4. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer. Check notes/engine.md's "a read never judges at a time before the writer's" against the design (a read can after the wall clock goes back).
5. Order property: one let-go/sides seed and "missed by the wakes" seeds left (issues/order-plain-fails-on-main.md); refused dispute writes (issues/refused-dispute-write-not-pulled.md).
6. Designated-node faces: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).


## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
