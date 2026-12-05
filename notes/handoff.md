# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The path); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat and Binnacle.

## In flight
Tess's order: get the dependent-things refactor and its direct consequences landed and basically working (notes/dependence-proposal.md, Build order); then run one or two safe workflow/cleanup jobs at a time; on a significant design call, finish other tasks and pause for her. Running: `purge-build` (per-blob delete keys out, bag writers delete), `pairing-cover` (pairing's sync wait never ends: holder stub coverage), `mint-actor` (mint admins must be actors; keyed mint admin rule out). Owed: one reviewer over step 3 and these; re-measure costs (notes/thing-cost.md); issues/actor-word-in-code.md (rename cleanup). Waiting on Tess: the vision edit (issues/vision-inconsistencies.md). Earlier findings:
- **Root-broken promises** (notes/promises.md, Broken at the root): umbrellas issues/dependent-things.md, issues/diverged-while-held.md, issues/roster-shown-past-promise.md, issues/work-grows-past-change.md, issues/waits-on-a-designated-node.md; on notes/priorities.md (The path).
- **Branch `cleat-addresses`** (worktree .worktrees/wt1, claimed, clean): superseded by the proposal; reference only (notes/carriage-design.md, Branch `cleat-addresses`). Delete it from GitHub and release wt1 once Tess adopts the proposal.
- **Forks**: issues/forks.md, Trial build (model core/test/tla/rotation/ForkCarry.tla).

## Waiting on Tess
- **Forks**: the proposal is issues/forks.md. Cleat's read: build only the keys half (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; she said build a trial, unmerged.
- **Dependent things**: notes/dependence-proposal.md, Build order.
- issues/readers-see-readers.md: proposal; question: writers always see every reader?
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
