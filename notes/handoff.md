# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The work); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat and Binnacle.

## In flight
The plan and its rules: notes/priorities.md. Running (Binnacle): `opens-build` (branch `opens-build`; reviewer and gate owed before merge), `rank-model` (rank model and deletion plan), `evidence-study`. Next: the lossless gate selection (run only the default tests a change can affect).
- **Root-broken promises** (notes/promises.md, Broken at the root): umbrellas issues/diverged-while-held.md, issues/roster-shown-past-promise.md, issues/work-grows-past-change.md, issues/waits-on-a-designated-node.md; on notes/priorities.md (The work).
- **Branch `cleat-addresses`** (worktree .worktrees/wt1, claimed, clean): superseded by the built carriage (notes/carriage-design.md); due to be deleted from GitHub, wt1 released.

## Waiting on Tess
- **Forks**: the proposal is issues/forks.md. Cleat's read: build only the keys half (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; she said build a trial, unmerged.
- issues/readers-see-readers.md: proposal; question: writers always see every reader?
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it (trust-first-seen lets a stolen admin node capture them).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
