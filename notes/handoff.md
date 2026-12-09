# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-netmodel`: model audit: retire models that do not check production code usefully, keep cheap oracles (notes/principles.md, Model before building); held-model and roles-model go to the coordinator before deletion (cleanup). Found two sync gaps (own statements lost with a drop or restore; a left member past its listing), to be filed as issues.
- `davit-store-sides-3`: owns finishing forks end to end: store sides pieces 3-4 (claims keep their clause; a secret for opening only opens), the spec rewrite of validity §5 and the store sections, the exclusion remainder, dropping tools/spec_remap.py; one review at the end (forward).
- `davit-checks`: review of the strict engine harness (4c55f48ee1: no product bugs, about 146 setups fixed); debug checks `checked_index` and `check_row` made proportional to change (workflow).
- `davit-verdicts-2`: owns verdicts end to end (notes/verdicts-design.md: State/Work split, drop table, retention, timeline stamps with addenda and validity, sync remnants, timers), folding in convergence piece 3, the record-blob face and issues/sims-must-hold-lacked.md; one review at the end (forward).

## Next, in order
Re-read and reorder as things land; this is the current best guess, not a script.
1. Forks: store sides pieces 3-4 (in flight, notes/store-sides-design.md), then rewrite spec/validity.md §5 and the store sections to the built design, and drop tools/spec_remap.py once the fork and convergence sections are rewritten. Left in exclusion: the path clause, tip adds (notes/forks-principle.md Build plan). Open for Tess later: which sides a store serves (issues/store-sides-found.md), after a two-fight ForkStore model.
2. Verdicts (notes/verdicts-design.md): piece 3 in flight, then retention tables, timeline stamps with addenda and validity, sync remnants, timers. Convergence piece 3 (inputs reach a node before it acts at a source, notes/convergence-design.md) and the record-blob face should become verdict reads: fold them in rather than building them apart.
3. Open bugs: a caught-up reader lacking a must-hold body (issues/sims-must-hold-lacked.md, untraced; likely a verdicts face); purged content shown as history once the last purge-on-replace setting drops (issues/history-settings-dropped-early.md).
4. Role inputs in bodies (issues/role-inputs-in-bodies.md): structural, not started; design first.
5. Snapshot reads pieces 4-7 (notes/snapshot-reads-design.md), built on the same memo system as verdicts; piece 7 adds the node's own wake timer (verdicts piece 7, timers: build once). Check notes/engine.md's "a read never judges at a time before the writer's" (a read can after the wall clock goes back).
6. The worst of work-grows-past-change (issues/work-grows-past-change.md).
7. Designated-node faces: relay via deposited copies, tip add and overlooked holder tests, deposit eviction, ended link (issues/waits-on-a-designated-node.md).
8. Order: a fixed history owed and a guessed gap (issues/order-gaps.md).
9. Test speed, standing workflow job (repeat): take the costliest tests and properties (`tools/pertest.py top`, issues/test-time.md) and fix a few at a time by notes/principles.md "Slow tests are fixed, never turned down": shrink each bug test to its case, share setup, rebuild random tests around the cases that find bugs, and fix wrong complexity in osis. Nuke and rewrite whole sets of tests around their properties, or nuke redundant ones outright ("The smallest test set that gets correctness"): less test code and less runtime each round. The gate was about 10 minutes before and the code base has not grown much.
10. Before alpha: an adversarial review across keys, forks and convergence, and the privacy session with Tess (Waiting on Tess).
11. Known failures to disabled tests (workflow, next free slot): each line of tools/known_failures.txt is traced now or its test disabled with `#[ignore = "issues/<file>.md"]` (notes/principles.md, A failure on main is traced or disabled promptly). Then delete what only served excused failures: the known list, rate replays, KNOWN-BUT-PASSED and STALE handling, tools/known_replay.py, the set-merge driver; keep the base replay and bisect only if a NEW failure still needs telling apart from a flake. notes/gate.md rewritten to match.
12. Carve-outs (issues/spec-rewrite.md §3: 28 candidates, the prose rewrite itself is done): the spec's remaining density is in these rules. Work through them as design jobs, one worker per related group (grant write kinds 1, 2, 10, 11; key upkeep 14-17; lost access 18; history 20-23), model-light, Tess for the marked ones.

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
