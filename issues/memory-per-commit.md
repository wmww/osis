# Memory per held commit is 20 times what is stored
> Summary: An idle commit costs memory for as long as it is held: about 60 KB across two nodes when last measured, against 3 KB on disk. Only what is being synced, looked up or written should. A million commits would be tens of GB.
> Priority: normal
> Tags: engine, sync, performance

**What it should be** (Tess): memory goes to what is being synced, looked up or written. An idle thing or commit costs disk alone. Nothing in the model stands against it: this is how the engine and sync are built.

**Cause**: the store holds the commits, but what was worked out of them is kept in memory alone, with what each answer read, so that it is judged again when that moves. A commit settled long ago keeps all of it. The same cause makes a start judge everything anew: issues/start-cost-grows-with-held.md, whose way (answers and what they read kept in the store under durable names, loaded on first touch) would end both.

A face of issues/work-grows-past-change.md. Measured with `tools/memprof` over osis-sync `memory::memory_per_commit_probe`; linear in commits held.
- **Followers, a third, unbounded**: about eight followed values per commit and node, in sync's read (`bodies`, `judged`, `local`, blob lists) and the engine (`per_unit/rows.rs`), each keeping its reads for as long as the commit is held, settled or not. Memory should follow what is live or changing: settled commits followed by coarser keys. A design question, modelled first.
- **The engine's structures per commit, a fifth**: perm's facts per content write (`MemStore`), which the store could give (notes/perm.md, The delta-facts seam); evidence; decoded headers.
- **Caches, a third, bounded** at 16 MB each, about 100 MB per node when full: a budget question for phones, not a leak.

Not checked since 9a635dabdb.
