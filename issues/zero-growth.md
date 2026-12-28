# Storage that grows with churn
> Summary: Set and map removals, deleted sequence elements and rotations leave something for good, so storage grows with how much was changed and not with what is live. The choices for Tess.
> Priority: normal
> Tags: engine, crdt, perm, spec, tests, tess-call

The goal (notes/growth.md): without history, repeated writes and making and releasing things grow nothing without bound. Replacing writes are flat and tested (osis-sync `growth::*_grow_nothing`).

**Set and map removals** each leave a tombstone, so making and releasing things grows the account's `holds.0` for good. It is there for an older add arriving late. In an account's home it is some 170 bytes for each thing made and let go, as the commits that make and drop the strong are named whole there (osis-sync `growth::TOMBSTONE_BYTES`), where one session's cost 42. With today's merge rules only two of three hold: a removal is final, a node may return after any time, no growth.

**For Tess**: accept it, or one of:
- **A causal context instead of tombstones**: the state keeps, per source, the counters it has applied, and an element a side lacks is gone if that side's context reaches it. All three hold, and growth is with the sources that ever wrote. A source today is one run of a node: either growth per run is fine, or each node gets a durable source, which links its writes across runs. It changes the principle of spec/crdt.md for sets and maps, so the crdt-model comes first.
- **A weaker finality**: where history is not kept, tombstones live in a buffer bounded by time or count, and an element removed long ago may come back from a stale node.

## Sequence dead records
A deleted element leaves a few bytes, since later elements take their place from it (spec/crdt.md §4.2). Tess left this open, low. Ending it needs positions that lean on nothing, at a cost in bytes and interleaving.

## Also
- A purge request stays for good, though one naming deltas by commit reaches nothing once each is past its `expires`. Proposed: forget it then, where the node held their headers as it applied. Not modelled.
- A lowering's list outlives the commits it names (issues/revoke-list-cost.md).
- Rows kept per thing ever seen: learned schemas (`d/`), held snapshots (`cv/`). What bounds them is not checked.
- A commit with one part nothing covers stays whole, and is judged again at every later replace of its other aspects.

Not checked since 42a2145b17.
