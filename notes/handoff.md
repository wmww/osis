# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The path); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat and Binnacle.

## In flight
Dependent things (notes/dependence-proposal.md; Tess adopted the direction): spec done; build 2a heads (8a3e19e7c5, reviewed) and 2b epochs and actors (landed by bff1249dc5) on main. 2b reviewed (NoLeak fix a0c0f02336). Step 3 pieces 1-2 landed partly (notes/dependence-proposal.md, Build order 3; ~195 tests ignored under `step 3` labels). Running: `carriage-4` (piece 2: change log, Wants/Found, spec gaps), `carriage-5` (piece 3: kept units, holder stubs), `rejudge-loop` (an engine loop on one order seed). One reviewer owed at the end of step 3. Waiting on Tess: purge (notes/purge-options.md, recommend bag writers; interim delete keys cause the known engine failures), the vision's Actor text (issues/actors-term.md). Earlier findings:
- **Root-broken promises** (notes/promises.md, Broken at the root): umbrellas issues/dependent-things.md, issues/diverged-while-held.md, issues/roster-shown-past-promise.md, issues/work-grows-past-change.md, issues/waits-on-a-designated-node.md; on notes/priorities.md (The path).
- **Branch `cleat-addresses`** (worktree .worktrees/wt1, claimed, clean): superseded by the proposal; reference only (notes/carriage-design.md, Branch `cleat-addresses`). Delete it from GitHub and release wt1 once Tess adopts the proposal.
- **Forks**: issues/forks.md, Trial build (model core/test/tla/rotation/ForkCarry.tla).

## Waiting on Tess
- **Forks**: the proposal is issues/forks.md. Cleat's read: build only the keys half (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; she said build a trial, unmerged.
- **Dependent things**: notes/dependence-proposal.md, Questions.
- issues/readers-see-readers.md: proposal; question: writers always see every reader?
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
