# One engine transaction reaches all that is due
> Summary: A purge, an expiry of many things at one time, retained copies that end together, or one thing with a long history go in one engine transaction. A crash undoes it whole, and a node stopped each time before its end never finishes.
> Priority: low
> Tags: engine, performance

Read, not measured. `leave` bounds how many things a step lets go of (notes/sync-leave.md, So much a step). Not bounded: `Engine::tick`, which settles every table whose keys the clock moved, so a node back after a month finds every message that expired meanwhile due at once (the worst); `Engine::lose`, for retained copies; one thing's release, loss or purge.

Direction: the tables give their due keys a bounded number at a time, and the engine says that more is due. A table's verdicts may rest on each other, so first list which may act in part.
