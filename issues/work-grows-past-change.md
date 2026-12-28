# Work grows with history, actors, units or total data
> Summary: Breaks Work in proportion to change (notes/principles.md, Fast by construction): about thirty places do work that grows with what is held or ever happened, not with what changed. The list of faces, and the cost goals that Tess has to set.
> Priority: normal
> Tags: tess-call, performance, engine, sync, spec

**For Tess**: which costs may grow with what is held rather than with what changed (notes/test-scale.md, Cost goals)? For each: allowed and stated, or a goal to build to?
- **A revoke** keeps 34 bytes per listed commit of the revoked party for good, again for each revoke (issues/revoke-list-cost.md).
- **A rotation** writes one seal per actor, so a revoke from a thing with many costs the network the square (issues/actor-key-churn.md).

vision/perf.md settles the rest: a cost growing only with one thing's role changes is fine unless its constant is large; everything that grows with the things held is a goal.

**Three causes**: rules whose inputs are history or actors (only a spec change helps); values rerun too widely (issues/derived-state-recomputed.md); whole loads where pages were meant (issues/paged-state-loaded-whole.md, issues/crdt-seq-linearization-cost.md).

## Faces
With history: issues/long-aspect-cost.md, issues/memory-per-commit.md. With units and things: issues/start-cost-grows-with-held.md, issues/many-units-cost.md, issues/many-things-cost.md, issues/plain-class-per-thing.md. And:
- **A thing's keys are read again whole**, with those of every actor its seals lead to, when one of its role commits moves (`State::read_roles`, `keys_by`), so a joiner taking n of them one by one does n² work (read).
- **A stranger that connects costs the node its whole set of actors** (read): `Opens::all_open` (core/sync/src/opens/share.rs) puts every permissions unit in each connection's work, and `Opens::reaches` walks from each up through all that reaches it. spec/sync-opens.md §4 Cost promises less. Direction: go down from what the peer may be named (`Set::by_actor`) to the actors those things reach.
- **A new actor under a chain of d actors**, each minted with the last as admin, costs a role walk linear in d, as its answer names everyone with a role up the chain (`View::roles_to`).

**An account's things read whole.** By sampling an account holding 100, then 1000 things it made. Each runs again at every new thing, role change and thing let go of, over every thing the account is named on:
- `State::read_unspent` of the account (engine keys/read.rs): the keys of all it reads. A tenth to a sixth of a step's work at 1000.
- `Engine::pass_wanted` of its permissions unit (engine waits/held.rs): the newest role arrival among them. A seventh at 1000. Note it at the actors its thing names as it comes.
- `names::judge` (engine retention/names.rs) reads each held snapshot of an aspect whole whenever a commit on it is forgotten: one thing let go of streams 4 KB of `holds.0` with 100 held, 42 KB with 1000 (counted). Goes with the purge build.

**What waits, walked at each step** (read): `Leave::passes_wanted`, `Read::passes_wanted`, `Read::settle_on`, and the keys `leave` had no room for. In memory. An index by unit was built and taken out: more to keep right than it saves.

Each face wants a count at n and 10n as a test, ignored on its issue until fixed. Constant factors are not this issue.
