# Work grows with history, actors, units or total data
> Summary: Breaks Work in proportion to change (notes/principles.md, Fast by construction): about thirty places do work that grows with what is held or ever happened, not with what changed. The list of faces, and the cost goals that Tess has to set.
> Priority: normal
> Tags: tess-call, performance, engine, sync, spec

**For Tess**: which costs may grow with what is held rather than with what changed (notes/test-scale.md, Cost goals)? For each: allowed and stated, or a goal to build to?
- **A revoke** keeps 34 bytes per listed commit of the revoked party for good, again for each revoke (issues/revoke-list-cost.md).
- **A rotation** writes one seal per actor, over 1 KB each, and every reader takes them all. So revoking one of m costs the network m squared (notes/thing-cost.md). Nesting things with actors cuts this at each level but the top. To model, if it is a goal: a node that may not rotate takes only the pages holding its own seals; what writers read of the others' seals (spec/keys.md §4 Due) decides how far that goes. Untested: that a rotation for thousands of actors stays within `MAX_BLOB`.

vision/perf.md settles the rest: a cost growing only with one thing's role changes is fine unless its constant is large; everything that grows with the things held is a goal.

**Three causes**: rules whose inputs are history or actors (only a spec change helps); values rerun too widely (issues/derived-state-recomputed.md); whole loads where pages were meant (issues/paged-state-loaded-whole.md, issues/long-text-cost.md).

## Faces
With history: issues/memory-per-commit.md, issues/engine-transaction-as-large-as-its-reach.md. With units and things: issues/many-units-cost.md, issues/many-things-cost.md. And:
- **A node that joins** fetches and judges the whole role timeline, and the successions of every actor on the grants, before it reads the newest page.
- **An aspect written in parts** (a map, a list) reads every body when a role change brings writes back or a winner falls. It needs an index from a write to the bodies it superseded. And store writes per message grow with the aspect, though stored size does not. Not checked since f14d35bf71.
- **Revoking a node from an account judges again how each thing of the account is held**, and none changes: the closure's `class_of` asks the node's role on each, which comes through the account. Engine `counts::an_account_of_many_things` lets these reads by (`Rereads`). Direction: such a thing takes its class from its mint admin's row, when asked. There must be one derivation: a second one left out the sides of forks and answered otherwise than the walk.
- **A thing's keys are read again whole**, with those of every actor its seals lead to, when one of its role commits moves (`State::read_roles`), so a joiner taking n of them one by one does n² work (read).
- **A role change costs the square of the thing's role commits** (profiled at 140 of them): `RoleLog::newest` (core/keys/src/basis.rs) asks of each held one what ends it rests on, and each answer walks back to the first. One walk from the oldest would give all.
- **A stranger that connects costs the node its whole set of actors** (read): `Opens::all_open` (core/sync/src/opens/share.rs) puts every key unit in each connection's work. spec/sync-opens.md §4 Cost promises less. Direction: go from what the peer may be named (`Set::by_actor`) to the actors those things name.
- **A connection that ends** walks every unit shared on any other (`Streams::closed`) and every kept unit shared (`Opens::found_again`), though it shared nothing (read).
- **Leftovers written in one transaction** (`Dating::rewritten_since`, engine retention/dating.rs) are read whole for each aspect it changed (read, no case counted): n² where a purge strips n aspects' snapshots at once. By aspect, as `Commits::changed_from` has them.
- **Whom the node acts as** (`State::behind`) is walked over every thing with an actor each time a grant on one of these moves. No count has many of them.
- **What a node trusts is one record** that lists every thing ever read (`Kept::read`) and is written whole as it moves (read): n things made write n² names.
- **While a fork stands or a role commit is hidden**, each role commit on whatever thing moves the one stamp of all sides (`Perms::sides_moved`), so every part and key read by sides is judged again. A stamp per thing would do.

**An account's things read whole.** By sampling an account holding 100, then 1000 things it made. Each runs again at every new thing, role change and thing let go of, over every thing the account is named on:
- `State::read_unspent` of the account (engine keys/read.rs): the keys of all it reads. A tenth to a sixth of a step's work at 1000.
- `Engine::pass_wanted` of its thing unit (engine waits/held.rs): the newest role arrival among them. A seventh at 1000. Note it at the actors its thing names as it comes.
- `names::judge` (engine retention/names.rs) reads each held snapshot of an aspect whole whenever a commit on it is forgotten: one thing let go of streams 4 KB of `holds.0` with 100 held, 42 KB with 1000 (counted). Goes with the purge build.

**What waits, walked at each step** (read): `Leave::passes_wanted`, `Read::passes_wanted`, `Read::settle_on`, and the keys `leave` had no room for. In memory. An index by unit was built and taken out: more to keep right than it saves.

Each face wants a count at n and 10n as a test, ignored on its issue until fixed. Constant factors are not this issue.
