# Snapshot absence
> Summary: spec/crdt.md §8 Absence claims a snapshot's tables name every commit its writer held with a delta on the aspect; neither Sources as specified nor the code's tables do.
> Priority: low
> Tags: spec, crdt

spec/crdt.md §8 Absence: "a commit the tables do not name left no write in the fragment, and is no commit the writer held with a delta on the aspect". Not true as written:
- Sources names the own source of a held session-form commit (§8 Sources, header held, however much of the body), but no table names a held commit-form commit that left no write in the fragment and is not in Absorbed: one not applied (its delta missing), or one Absorbed leaves out (a `secrets.0` commit writing a live record the fragment leaves out).
- The code (`held_sources` in core/engine/src/retention/snapshot.rs) lists a commit's own source only when some part of it is held as a body or leftover, not on its header alone, so it disagrees with §8 Sources too.

Settle what Absence must promise (what readers rely on: `reaches`, purge facts), then make Sources, Absorbed and the code agree with it.
