# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The work); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Binnacle.

## In flight
Nothing running. The plan and its rules: notes/priorities.md; Tess's standing direction there: failures are indicators, not the oracle; green-but-broken is worse than red; every change is worker, fresh reviewer, gate, merge; about half the agents on workflow and cleanup; simplify freely at agent cost.

**Forks filter, not landed** (primary workstream; branch `Binnacle-filter-design`, head 53cdc0615c, one design commit rebased on main plus a review commit; `forks-build` is its superseded parent, delete it once this lands). Design: notes/forks-design.md, spec §5.4 on the branch. The final review's gate found:
- NEW, blocking: osis-engine `order::held_set_decides_exhaustive` and `_plain` at `OSIS_ORDER_SEED=574307737913` panic "the walk reads behind an input": a commit's walk inputs move with nothing marking it stale. Shrunk (`OSIS_ORDER_LEN=40 OSIS_ORDER_SHRINK=1`) to 4 steps: `RemoveFlow { by: 2, t: 1, holder: 0, lower: true }`, `RemoveFlow { by: 0, t: 7, holder: 2, lower: false }`, `Lower { by: 0, t: 0, holder: 2, at: 2, to_read: true }`, `NestedItem { by: 2, other: 1, t: 7, k: 0, compact: true, also: true }`. Likely a side or filter change not reaching the stale set.
- NEW-COST: roles-model tests 21.6 G against their line 11 (slim by value or raise with a reason).
- Design points the reviewer raised (not blockers): the cycle-and-union rule likely stands in for a missing case (a lowering contesting its own commit: exclude it and let void handle it); issue fork-release-records-sides (letting go of filtered commits records sides and gone marks, so readings depend on release timing beyond held-first; spec §5.4 Sides vs What a node keeps contradict); one rule outside the subsystem (Stale reading own boxes; removable, notes say how).
Fix the two NEW items (and preferably the cycle case), re-gate, land.

**Next after forks**: the spec rewrite (issues/spec-rewrite.md: tooling step first — citation remap, section numbers out of test names — then nine pieces, each reviewed old against new without adding carve-outs back).

## Waiting on Tess
- issues/keeper-learns-past-promise.md: six issues break "a node keeping data unread learns only counts, sizes and timing"; keep the promise (and pay, e.g. a separate encryption per kept unit) or state a weaker one.
- issues/roster-shown-past-promise.md: who sees the roster; grew with stub coverage and Found serving things a sharing point once covered (a narrower rule was judged infeasible at keepers).
- issues/readers-see-readers.md: writers always see every reader?
- issues/vision-inconsistencies.md: her vision edits.
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it (trust-first-seen lets a stolen admin node capture them).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
