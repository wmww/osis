# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-netmodel`: review of 9ad233825f (Held tops and codec); NetStream/NetShared modelled to the current opens rules, the digest and Lost flags dropped (cleanup). Gate7 landed: `date_due` share of `rotation_holds_large` about 22% to 18%; the rest is spread (debug `check_row` a quarter).
- `davit-store-sides`: build notes/store-sides-design.md pieces 1-4 (forward). History redesign reviewed (ad62c2dcb9): `Dropped::dated` kept; settings kept by the timeline, not by bodies held; differential `setting::heard_in_any_order_large` built. Left: issues/history-settings-dropped-early.md (the last purge-on-replace setting dropped: purged content can show as history).
- `davit-harness-found`: engine harness `answer_wants` spec-strict (issues/engine-harness-loose-found.md) (cleanup). Models review landed (081c31497f): held-model purge author fixed (the author rename had swapped it); NetStream digest/Lost rework stays in issues/models-lag.md.
- `davit-verdicts-review`: review of verdicts pieces 1-2 (088d76dafc, 0d263234f1, 958133d365): unrecorded reads left, one drop reason per part, issues/class-row-and-walk-differ.md (forward).

## Next, in order
1. Forks: piece 5 (stores judge by every side, via the trial switch), then rewrite spec/validity.md §5 to the built design and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan).
2. Verdicts (notes/verdicts-design.md): pieces 3-7 after 1-2 (drop table, retention tables, timeline stamps then addenda and validity, sync remnants, timers). The record-blob face needs its verdict to read what awaits the record (`Indexes::awaits`, stamped). Store sides build (notes/store-sides-design.md) once the budget removal lands.
3. History: landed and reviewed (notes/engine-retention-history.md). Left: the last purge-on-replace setting dropped once no known commit predates its end, so a body written under it arriving later can show as history (issues/history-settings-dropped-early.md).
4. Convergence: piece 3 (inputs first). notes/convergence-design.md.
5. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer. Check notes/engine.md's "a read never judges at a time before the writer's" against the design (a read can after the wall clock goes back).
6. Order property: one let-go/sides seed and "missed by the wakes" seeds left (issues/order-plain-fails-on-main.md).
7. Designated-node faces: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).
8. Debug checks proportional to change (workflow): the drop's index check (`checked_index`) and the held-write date check (`check_row`) rebuild whole; make each check what a transaction touched, keeping what it catches (notes/principles.md, The gate is the only tier; issues/test-time.md).

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
