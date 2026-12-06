# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (The work); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat and Binnacle.

## In flight
The plan and its rules: notes/priorities.md. Tess away; stop and wait for her on serious trouble (a model-level trade-off). Running (Binnacle): `forks-build` (branch, primary), `boxed-roles-2` (branch `Binnacle-boxed-roles`, engine half), `epoch-serve` (ceilings and open levels). Merged: the opens redesign (1489f5b349), a holder's close (un-making and destruction end its roles), link finalize, evidence simplifications. The adversarial reviews of the dependent-things design and of opens membership are filed as issues (notes/priorities.md, item 2 lists them); on landing, `epoch-serve` deletes issues/ceiling-by-log-position.md and issues/lower-credential-keeps-open-level.md. Next: the adversarial review of derived vs boxed roles once they merge; cleanup beside.

## Waiting on Tess
- **Forks**: the proposal is issues/forks.md. Cleat's read: build only the keys half (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; she said build a trial, unmerged.
- issues/readers-see-readers.md: proposal; question: writers always see every reader?
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or head without reading it (trust-first-seen lets a stolen admin node capture them).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
