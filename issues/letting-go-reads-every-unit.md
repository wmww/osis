# Letting go of a thing reads every unit synced
> Summary: For each blob whose last entry went, sync asks every unit it syncs whether a source still shows the blob there. So letting go of n things costs n squared reads, and one step holds the node's lock for as long as it syncs many units, however few things it lets go of.
> Priority: normal
> Tags: sync, performance

`Carriers::unnamed` (core/sync/src/store/follow.rs) calls `Store::shown_whole`, which walks `syncs()` and reads the presence rows of the blob under each, in both parts. Its doc says so: O(the units synced). Profiled in a debug build, a node on its own letting go of 3000 things in 3 steps: 43% of all samples are in `shown_whole`. The steps bound what lands (notes/sync-leave.md, So much a step), not this.

The rows' index is by unit, tag and key (`row_index_key` in core/store/src/record.rs, `index_prefix` in core/sync/src/store/source.rs), as a unit that goes takes its rows with it. The question here is by key alone.

Direction: an index of presence rows by blob, at one more row per entry a source shows, or a rule that names the units a blob can be shown under from the blob itself. The second costs nothing to store and needs checking against what a peer may show.
