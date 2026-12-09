# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-budget-review`: review of the peer budget removal (1fe5a3e5d8); trace issues/far-keyset-unheld-after-stub-send.md (cleanup).
- `davit-history-redesign`: history kept while every setting since replacement kept it (forward). Store sides design written (notes/store-sides-design.md): one view of a unit's readings, holding and opening blind to sides, every entry of what admitted it; build after the budget removal lands. Opening without the role: Tess agreed to the note's rule (spec/keys.md §9, §15 to follow it; the rotation_holds property to drop epochs the settled side excludes). Its Q2 (issues/store-sides-found.md) waits on a two-fight ForkStore model first.
- `davit-models-review`: review of whole lists (447c7fa463); NetStream digest/Lost flags; the unfiled held-model `histories_reach_destructions_unknown_things_and_settings_plain` failure (cleanup).
- `davit-verdicts-1`: notes/verdicts-design.md pieces 1-2 (memo pieces, the pend table; deletes the pending wake index) (forward).

## Next, in order
1. Forks: piece 5 (stores judge by every side, via the trial switch), then rewrite spec/validity.md §5 to the built design and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan).
2. Verdicts (notes/verdicts-design.md): pieces 3-7 after 1-2 (drop table, retention tables, timeline stamps then addenda and validity, sync remnants, timers). The record-blob face needs its verdict to read what awaits the record (stamp `Waits::on_record`). Store sides build (notes/store-sides-design.md) once the budget removal lands.
3. History redesign: landed (notes/engine-retention-history.md). Left: the setting's randomized differential (notes/convergence-design.md piece 2); settings dropped early (issues/history-settings-dropped-early.md, tess-call).
4. Convergence: piece 3 (inputs first). notes/convergence-design.md.
5. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer. Check notes/engine.md's "a read never judges at a time before the writer's" against the design (a read can after the wall clock goes back).
6. Order property: one let-go/sides seed and "missed by the wakes" seeds left (issues/order-plain-fails-on-main.md).
7. Designated-node faces: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).


## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
