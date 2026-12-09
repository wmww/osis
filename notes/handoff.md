# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-budget-removal`: delete the whole peer budget (charges, hand-off, mark; every role commit brought is held), plain rules where a case needs one, the rest into issues/resource-limits.md; judge the rows bound alike (cleanup). Gate5 review landed (dae948443a); its open lead: a part dropped with its destroyed thing and later re-marked invalid gets no late-copy wake.
- `davit-history-redesign`: history kept while every setting since replacement kept it (forward). Store sides design written (notes/store-sides-design.md): one view of a unit's readings, holding and opening blind to sides, every entry of what admitted it; build after the budget removal lands. Opening without the role: Tess agreed to the note's rule (spec/keys.md §9, §15 to follow it; the rotation_holds property to drop epochs the settled side excludes). Its Q2 (issues/store-sides-found.md) waits on a two-fight ForkStore model first.
- `davit-gate6`: review of the terms finish (4c3c11c7dc, dc91b538d3); property cost cut by perf and design (workflow). Signer is gone but `signers.0`; the steps models still name the old build (issues/deprecated-terms.md).
- `davit-verdicts-1`: notes/verdicts-design.md pieces 1-2 (memo pieces, the pend table; deletes the pending wake index) (forward).

## Next, in order
1. Forks: piece 5 (stores judge by every side, via the trial switch), then rewrite spec/validity.md §5 to the built design and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan).
2. Verdicts (notes/verdicts-design.md): pieces 3-7 after 1-2 (drop table, retention tables, timeline stamps then addenda and validity, sync remnants, timers). The record-blob face needs its verdict to read what awaits the record (stamp `Waits::on_record`). Store sides build (notes/store-sides-design.md) once the budget removal lands.
3. History redesign (Tess agreed): a body is in history at t only while every setting in force since its replacement (by setting `ts`, not arrival) kept it, so leaving history is final and growing a setting revives nothing; shrinking acts at once. The floor becomes this rule's per-AK setting timeline (one mechanism); settings are kept back to the oldest replaced-at of a body in history. A late setting with an earlier `ts`: a node fetches a dropped body whose header `ts` plus the old window reaches the setting's `ts` from any source showing it, and judges it on arrival (forgotten reads as never received, so a holder met later brings it back alike). A body being fetched back must not drop again while missing (today a missing part's keep bound is 0). Check the header is kept exactly while a row names the commit. Today's retroactive setting (spec/history.md §3 "whatever a body's `ts`") shows a body out of history again once the setting grows: a bug. Check other judgements for that backward reach. Replaces issues/history-of-a-body-not-held.md.
4. Convergence: piece 3 (inputs first); the setting as a drop input once issues/history-of-a-body-not-held.md is decided. notes/convergence-design.md.
5. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md); piece 7 adds the node's own wake timer. Check notes/engine.md's "a read never judges at a time before the writer's" against the design (a read can after the wall clock goes back).
6. Order property: one let-go/sides seed and "missed by the wakes" seeds left (issues/order-plain-fails-on-main.md); refused dispute writes (issues/refused-dispute-write-not-pulled.md).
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
