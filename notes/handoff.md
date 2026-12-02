# Handoff
> Summary: For the next coordinator: what is in flight, reviews owed, what waits on Tess. The route is notes/priorities.md (First); standing rules are notes/agents/coordinator.md and notes/principles.md. Written by Cleat.

## In flight
- **Entry rows** (slim-design F): landed (0274d4e958), review `cleat-entry-rows-review` running. Then: the store stamp fix (issues/store-stamp-revert-uncharged.md; the verdict is now the step index it verified under).
- **Reads never wait on applies** (`cleat-reads`, issues/ui-thread-waits-on-node.md option 1): design first, build only if direct; review owed after it lands.
- **Inbox rename** (`cleat-inbox-names`, issues/inbox-names.md): rename only, no review.
- **Sync ID tail** (issues/sync-id-is-tid.md): the "sync ID" → tid rename and the sync-only cut's sync ID field; after the above land (they share files).

## Waiting on Tess
- **Forks**: the proposal is on local branch `tern-forks-design` (issues/forks.md), not landed. Cleat's read: build only the key part (other side's keys used for nothing, grants name the holder keyset, storage by own side); restate "one side per party" (notes/write-path.md F6) as "a write counts wherever its writer is valid unless it shows a side", which drops rule 6; part 4 (per-thing headers) is unrelated and goes to its own issue. Asked Tess; no answer yet. Nothing built or modelled.
- issues/dropped-promises.md (from dissolving spec/requirements.md).
- Every other question is an issue tagged `tess-call`.

## Not to build
- A role or relation giving one thing standing to find another, and a request/accept exchange for first contact: both dropped.
- Outsiders verifying a thing's keys or steps without reading it (trust-first-seen lets a stolen admin node capture them; per-admin step credentials are a second fork rule).
- A list on a holder of what it holds roles on (grants belong to things).
- No grant list with the holder, no taken or accepted grant, no fire kept as proof; no reachability tied to admin structure; no "person" concept: accounts are not people.
