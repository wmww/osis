# Memory per held commit is 20 times what is stored, most of it followers and caches of every held commit
> Summary: Live heap per held commit is about 20 times what is stored, linear in commits held: about a third the followers of every held commit for its life (keys, their reads, rows), a third caches bounded at 16 MB each, the rest engine per-commit structures. Attribution and the changes: notes/slim-design.md H.
> Priority: normal
> Tags: engine, sync, performance

A face of issues/work-grows-past-change.md.

Measured with `tools/memprof` over sync `memory::memory_per_commit_probe` (two sizes, `--report A B --per`); the reads held per commit are counted by `memory::a_held_commit_keeps_the_reads_of_its_own_facts`. Left (slim-design H, Change):
- The followers keep a reactive record of every held commit, settled or not: about 8 followed keys a commit a node (sync read's `bodies`, `judged`, `local`, blob lists; the engine's `sync_bodies`, `sync_body_rows`, `read_facts`, `held_fates`), each with its slot, key and value, its reads (`Dep` and index entry) and its row. The reads are the commit's own facts, so what is left is the per-key record itself: memory in what is live or changing, not in what is held, needs settled commits followed by coarser keys. Design question, model first.
- perm's delta facts per content write (`MemStore`): out of memory only through a store-read `paths::Store`, the engine's first index read on demand (notes/perm-paths.md, The delta-facts seam).

notes/test-scale.md Scale asks for millions of things a node holds; at tens of KB a commit, a million commits is tens of GB.
