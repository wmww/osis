# One engine transaction reaches all that is due
> Summary: A purge, an expiry of many things at one time, the retained copies that end together, or one thing with a long history go in one engine transaction. It is one landing: a crash undoes it whole, and a node stopped each time before its end never finishes.
> Priority: low
> Tags: engine, performance

Read from code, not measured. `leave` bounds how many things one step lets go of (notes/sync-leave.md, So much a step). Three paths beside it do not:
- `Engine::tick` settles every verdict table whose keys the clock moved in one transaction (`Engine::moved_between`). A node back after a month finds every message that expired meanwhile due at once.
- `Engine::lose` ends every retained copy that hangs on nothing.
- One thing's release, loss or purge drops every body on it.

The first matters most, and was one transaction before steps staged too. Direction: the tables give their due keys a bounded number at a time, and the engine says that more is due. A table's verdicts may rest on each other, so first list which tables may act in part.
