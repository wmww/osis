# Work grows with history, actors, units or total data
> Summary: Breaks Work in proportion to change (notes/principles.md, Fast by construction): about thirty places do work that grows with what is held or ever happened, not with what changed. The list of faces, and the cost goals that Tess has to set.
> Priority: normal
> Tags: tess-call, performance, engine, sync, spec

## Question for Tess
Which costs may grow with what is held rather than with what changed (notes/test-scale.md, Cost goals)? For each: allowed and stated, or a goal to build to?
- **A revoke** keeps 34 bytes per listed commit of the revoked party for good, again for each revoke (issues/removal-list-cost.md).
- **A rotation** writes one sealed key per actor, so a revoke from a thing with many costs the network the square (issues/holder-key-churn.md).

vision/perf.md settles the rest. A thing with hundreds of role changes must work well, so a cost growing only with one thing's role changes is fine unless its constant is large. Tens of millions of things on a node must work, so a node start (issues/start-cost-grows-with-held.md) and everything else that grows with things held is a goal.

## Three causes
1. **Rules whose inputs are history or actors**: evidence taking every grant write, a revoke's list, every reader fetching every sealed key. Only a spec change helps.
2. **Values rerun too widely** (issues/derived-state-recomputed.md).
3. **Whole loads** where pages were meant.

## Faces
With history:
- issues/long-aspect-cost.md, issues/memory-per-commit.md.
- A revoke loads more pages of state the more rotations the thing had (seen, not confirmed).

With units and things:
- issues/many-units-cost.md, issues/many-things-cost.md, issues/plain-class-per-thing.md, issues/record-chain-depth-cost.md.
- A thing's keys are read again whole, with those of every actor its sealed keys lead to, when one of its role commits moves (`State::read_roles`, `keys_by`), so a joiner taking n of them one by one does n² work (read, not counted).

**An account's things read whole.** Seen by sampling an account holding 100, then 1000 things it made; not counted by a test. Each runs again at every new thing, role change and thing let go of, over every thing the account is named on:
- `State::read_unspent` of the account (engine keys/read.rs): the keys of all it reads. A tenth to a sixth of a step's work at 1000.
- `Engine::pass_wanted` of its permissions unit (engine waits/held.rs): the newest role arrival among them. A seventh at 1000. A role arrival could be noted at the actors its thing names as it comes.
- `Timelines::moved` (engine/held.rs) goes over every cached answer of roles and ways. Cheap a thing.

**What waits, walked at each step** (read, not counted alone): `Leave::passes_wanted` and `Read::passes_wanted` are given to status whole, `Read::settle_on` goes over its waits, and `leave` looks again at each key it had no room for. All in memory. An index by unit was built for these and taken out: more to keep right than it saves.

**An account's strongs read whole.** Counted: one thing let go of streams 4 KB of `holds.0` with 100 held, 42 KB with 1000.
- `names::judge` (engine retention/names.rs) reads each held snapshot of an aspect whole whenever a commit on it is forgotten. So each step letting go of things, and each single one let go of, reads all `holds.0` holds. Direction: ask the snapshot for the stamps of the names that came, by page.

Whole loads: issues/paged-state-loaded-whole.md, issues/crdt-seq-linearization-cost.md.

Each face wants a count at n and 10n as a test (notes/test-scale.md), ignored on its issue until fixed. Constant factors are not this issue.
