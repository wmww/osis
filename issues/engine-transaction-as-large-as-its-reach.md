# One engine transaction reaches all that is due
> Summary: A purge of many messages, an expiry of many things at one time, or retained copies that end together go in one engine transaction, under the engine's lock. A crash undoes it whole, and a node stopped each time before its end never finishes.
> Priority: low
> Tags: engine, perm, performance

Read, not measured. `leave` bounds how many things a step lets go of (notes/sync-leave.md, So much a step). Not bounded:
- **`Engine::tick`** settles every table whose keys the clock moved, so a node back after a month finds every message that expired meanwhile due at once (the worst).
- **A purge**: tens of KB of memory per delta, so a flood of ten million messages cannot be purged by one request (`osis_chat::purge_sent` writes one). A hostile admin's role changes that bring R named purge requests back cost every node R, again and again.
- `Engine::lose`, for retained copies, and one thing's release or loss.

Direction: the tables give their due keys a bounded number at a time, and the engine says that more is due. Verdicts may rest on each other, so first list which may act in part.
