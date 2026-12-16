# Memory per held commit is 20 times what is stored
> Summary: About 60 KB of live memory per small commit across two nodes, against 3 KB on disk: followers of every held commit, which never end, are the part to design away.
> Priority: normal
> Tags: engine, sync, performance

A face of issues/work-grows-past-change.md. Measured with `tools/memprof` over osis-sync `memory::memory_per_commit_probe`, linear in commits held. A million commits would be tens of GB.

- **Followers, a third, unbounded**: about eight followed values per commit and node, in sync's read (`bodies`, `judged`, `local`, blob lists) and the engine (`body_units`, `unit_bodies`, `read_facts`, `held_fates`), each keeping its reads for as long as the commit is held, settled or not. The reads are the commit's own facts, and what belongs to the thing is already shared per thing. So memory has to follow what is live or changing: settled commits followed by coarser keys. A design question, modelled first.
- **The engine's structures per commit, a fifth**: perm's facts per content write (`MemStore`), which could be read from the store instead (notes/perm-paths.md, The delta-facts seam); evidence; decoded headers.
- **Caches, a third, bounded** at 16 MB each, about 100 MB per node when full. A budget question for phones, not a leak.

Not checked since 9a635dabdb.
