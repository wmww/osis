# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The path); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat.

## In flight
- **Sync rules that lose data or break convergence** (`cleat-sync-unbuilt`, issues/sync-unbuilt.md): building row by row; review owed after it lands.
- **Forks trial**: done, stopped at the model (issues/forks.md, Trial build; model core/test/tla/rotation/ForkCarry.tla). Rules 2-4 hold; dropping rule 6 leaks; a write naming its read epoch fixes it in the model. Open for Tess: a side with no admin of a thing has no step or sync rotation of its own there.
- **Dependent/independent audit**: done (issues/behaviour-depends-on-own-keys.md); two divergences need design, filed `tess-call`: issues/dependent-carriage.md, issues/public-read-through-holders.md.
- **Sync ID tail** (issues/sync-id-is-tid.md): the "sync ID" → tid rename and the cut's field, after `cleat-sync-unbuilt` lands (same files).

## Waiting on Tess
- **Forks**: the proposal is issues/forks.md. Cleat's read: build only the keys half (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; she said build a trial, unmerged.
- issues/readers-see-readers.md: proposal; question: writers always see every reader?
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
