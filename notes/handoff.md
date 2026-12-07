# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The work); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat and Binnacle.

## In flight
The plan and its rules: notes/priorities.md. Tess away; stop and wait for her on serious trouble (a model-level trade-off). Running (Binnacle): `forks-build-13` (branch `forks-build`: default sides go when their fight closes; rebase; then re-review). Merged since: boxed roles, freeze fix, ended-cost, stub-names, stub-answers, paths-content model fix, untested-rules passes. Next after forks: the spec rewrite (issues/spec-rewrite.md), tooling step first. For Tess when back: issues/keeper-learns-past-promise.md, issues/roster-shown-past-promise.md (grew: stub coverage and Found keep serving once-covered things).

**Forks filter not landed** (review `forks-final-review`, branch `Binnacle-filter-design` at 53cdc0615c, review commit on top): the gate found a NEW failure the branch causes (passes on the base): osis-engine `order::held_set_decides_exhaustive` and `_plain` at `OSIS_ORDER_SEED=574307737913` panic "the walk reads behind an input": a commit's walk inputs move with nothing marking it stale, so validity can be judged from an old reading. Shrunk (`OSIS_ORDER_LEN=40 OSIS_ORDER_SHRINK=1`) to 4 steps: `RemoveFlow { by: 2, t: 1, holder: 0, lower: true }`, `RemoveFlow { by: 0, t: 7, holder: 2, lower: false }`, `Lower { by: 0, t: 0, holder: 2, at: 2, to_read: true }`, `NestedItem { by: 2, other: 1, t: 7, k: 0, compact: true, also: true }`: two nodes removing each other, then a write. Likely a side or filter change not reaching the stale set. Also NEW-COST: roles-model 21.6 G against its line 11 (raise with a reason or slim). Fix both, then gate again. Not a blocker but open: the branch's issue fork-release-records-sides (letting go of filtered commits records sides and gone marks, so readings depend on release timing, beyond held-first).

## Waiting on Tess
- **Forks**: the proposal is issues/forks.md. Cleat's read: build only the keys half (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; she said build a trial, unmerged.
- issues/readers-see-readers.md: proposal; question: writers always see every reader?
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it (trust-first-seen lets a stolen admin node capture them).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
