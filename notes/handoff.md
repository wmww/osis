# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The path); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat and Binnacle.

## In flight
Tess's direction (after the dependent-things refactor): (1) forks is the next design talk, then a major spec rewrite; (2) main working and acceptable; (3) smooth workflow, the gate under 10 minutes; (4) simplify: root out machinery a refactor left unneeded. Workflow: every change is worker, then a fresh reviewer, then the gate, then merge (an hour or two for a big job, half an hour for a small one). Up to four agents including reviewers, about half on workflow/cleanup. Opens (spec/sync-opens.md §6 membership): bug-fixing paused but for data loss and security; a redesign study runs; simplifying it at agent cost alone needs no confirmation; a trade-off touching behaviour or performance goes to Tess with alternatives.
- **Root-broken promises** (notes/promises.md, Broken at the root): umbrellas issues/diverged-while-held.md, issues/roster-shown-past-promise.md, issues/work-grows-past-change.md, issues/waits-on-a-designated-node.md; on notes/priorities.md (The path).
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
