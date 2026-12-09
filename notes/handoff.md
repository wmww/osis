# Handoff
> Summary: For the next coordinator: what is in flight, what comes next, what waits on Tess. The route is notes/priorities.md; standing rules notes/agents/coordinator.md. Written by Davit.

## In flight
- `davit-netmodel`: review of 9ad233825f (Held tops and codec); NetStream/NetShared modelled to the current opens rules, the digest and Lost flags dropped (cleanup). Gate7 landed: `date_due` share of `rotation_holds_large` about 22% to 18%; the rest is spread (debug `check_row` a quarter).
- `davit-store-sides-2`: review of store sides pieces 1-2 (c2427393fd, 934772a707); claims under the general rule (a box gives for opening whenever it does not give for a role); pieces 3 (the view) and 4 (`SIDES_MAX` per group) (forward). The rotation leak seed passes; the deposit issue is closed.
- `davit-checks`: review of the strict engine harness (4c55f48ee1: no product bugs, about 146 setups fixed); debug checks `checked_index` and `check_row` made proportional to change (workflow).
- `davit-verdicts-2`: verdicts State/Work split, then piece 3 (drop table), the record-blob face if it falls out (forward). Pieces 1-2 reviewed (8ed2e2aee7): every listed order seed passes now; issues/order-gaps.md keeps the owed fixed history.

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

## Waiting on Tess
- Every other question is an issue tagged `tess-call`.

## Pending
- `wt` 0.7.0 is installed at user scope; sessions started before it run 0.6.1. Once a fresh coordinator session runs 0.7.0, drop: in tools/claim the key-change wipe in fuzz_target() (the cargo-fuzz release-profile removal may stay), the bisect reset, the "release still pruning, retry" hint, and holder()'s re-marking except for the worker-to-reviewer handoff of a still-claimed tree; in .claude/wt-mark the build-key shortcut (target/.wt-mark-key, touch -a); in notes/build.md (Worktrees, Release) the advice to wait for `wt list` to show a tree free.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it.
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
