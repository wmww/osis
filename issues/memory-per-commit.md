# What is idle costs memory, and a start judges all of it again
> Summary: An idle commit costs about 24 KB of memory on each node and an idle thing about 90 KB, for as long as they are held, and opening a store judges every one again. Only what is being synced, looked up or written should cost memory, and a start only what is not at rest.
> Priority: normal
> Tags: engine, sync, perm, performance

**What it should be** (Tess): memory goes to what is being synced, looked up or written. An idle thing or commit costs disk alone. vision/perf.md asks for tens of millions of things on a node.

**Cause** (measured and read): what was worked out of each held commit and thing lives in memory alone, with what each answer read, for as long as it is held, so that it is judged again when that moves. Nothing of it is on disk, so a start works it out anew: 1.2 ms a commit, 6 ms or more a thing.

**The way**: notes/studies/idle-memory.md. What is at rest is rows, and what moves finds what rests on it by an index. Steps, in order:
1. osis-perm keeps nothing of content and reads one thing at a time: issues/design-pass.md, Steps, 4.
2. `Core::states`, which keeps every aspect's state once touched, gets a bound, by the bytes of states read and written: to weigh a state at each write would cost the whole of it. After the rebuild of paged states, which changes the same functions.
3. Validity of commits at rest without a follower, with the check that every read has a way back. This tries the design: nothing after it starts before it holds.
4. The other engine tables; then the engine's indexes read from their rows; then sync's read and status.

**Beside it**: a start also opens again each entry whose commit is still owed a part, since which those are is kept in memory alone. A peer can add such entries; each costs one opening a start. Direction, if it proves to cost: a stored fact per commit, what its last reopening covered (`Indexes::redeliver_found`), written when sync lets the name go (`Engine::redelivered`). Written when the commit is named, a reopening that a restart cuts short would stay unmade.

**Without a clear answer yet**: the study, Open.

A face of issues/work-grows-past-change.md. Measure with `tools/memprof` (notes/test-harnesses.md, Measuring).
