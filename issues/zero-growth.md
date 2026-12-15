# Storage that grows with churn
> Summary: Set and map removals, deleted sequence elements and rotations leave something for good, so storage grows with how much was changed and not with what is live; a removal's list outlives the commits it names. The choices for Tess.
> Priority: normal
> Tags: engine, crdt, perm, spec, tests, tess-call

The goal (notes/test-scale.md, Scale): without history, repeated writes and making and releasing things grow nothing without bound. Role changes may grow a thing modestly. Replacing writes are flat and tested (osis-sync `growth::*_grow_nothing`).

## Set and map removals
Each leaves a tombstone, so making and releasing things grows the account's `holds.0` for good. It is there for an older add arriving late from a node that never saw the removal. With today's merge rules only two of three hold: a removal is final, a node may return after any time, no growth. No cover can drop it, and nobody can know that every reader has seen it.

**For Tess**:
- **A causal context instead of tombstones**: the state keeps, per source, the counters it has applied, and an element a side lacks is gone if that side's context reaches it. All three hold, and growth is with the sources that ever wrote. But a source today is one run of a node. Either growth per run is fine, or each node gets a durable source whose counters survive a crash, which links its writes across runs. It changes the principle of spec/crdt.md for sets and maps, so the crdt-model comes first.
- **A weaker finality**: where history is not kept, tombstones live in a buffer bounded by time or count, and an element removed long ago may come back from a stale node.

## Sequences
A deleted element leaves a record of a few bytes, since later elements take their place from it (spec/crdt.md §4.2). Tess left this open, low: ending it needs positions that lean on nothing, at a cost in bytes and interleaving, and a goal that allows a few bytes per deleted element would settle it.

## Keys
Each rotation leaves a tombstone per box it removes (40 B) and per keyset (50 B per role). They name the commit that wrote the record, which judgements read. Possible: a reset of the field by a rotator once every holder has passed it.

## A removal's list
It is part of the removal, kept whole for good (notes/write-path.md §2, E4). Where history was kept, it goes on naming commits long gone: a leak (notes/principles.md, Close leaks). An entry for content is dead at a node that forgot the commit, but must be back if the commit comes back; entries for role commits never die.
- **Tried in a model**: entries leave with the commit they name and come back with it. That reads right. But every way of carrying them either let a removal arrive without an entry it needs, or kept them all.
- Rejected: listing only what is recent (the removed party chose the stamps); a later role commit compacting earlier lists (two admins compact differently, giving two readings).

## Also
- Rows kept per thing ever seen: learned schemas (`d/`), held snapshots (`cv/`). What bounds them is not checked.
- A commit with one part nothing covers stays whole, and is judged again at every later replace of its other aspects.
