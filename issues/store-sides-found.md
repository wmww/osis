# A blind store tries every combination of fork sides
> Summary: A node keeping a thing in a blind store tries each way of trusting the forks that reach it, up to `SIDES_MAX`, so past six forks some sides go unserved, deletes by another than the stamp's signer are refused, and earlier content of a losing side is handed on to nobody; a removed admin can make the forks. Direction, modelled: judge each operation by the side its own epoch names.
> Priority: normal
> Tags: engine, sync, keys, security, tests, keys-rethink

As built: notes/forks-store.md. Models: core/test/tla/forks/README.md (`ForkNamed`). Part of what Tess's rethink may replace.

## Direction
Every epoch and role entry says which side it is on: by the fork lowerings its names give, and by its commit's path. Every other fork is read the node's own way, and no answer depends on that.
- **Head**: an epoch current and not blocked on its own side, superseded only by one that agrees with its sides and names no further fork.
- **An operation** is judged by the epoch it uses: a stamp by its key's, an open by its sync epoch. A Delete needs a side both the key and the entry are on, or an entry no side takes.
- So no enumeration and no cap: one walk per distinct side among held epochs, moved by what changed (What it costs today). "Stores serve every side" becomes "every side whose epochs are not blocked".

It rests on the duty to rotate for every carried lowering, which is built (notes/forks-principle.md). Still to build:
- **Sides by path**: an entry may be valid on one side by its path alone. Unchecked against the walk where a path's validity rests on another fork.
- **The head rule**: `heads::head_of` drops epochs with an uncovered departure only. It must also drop one blocked by the duty, by a box, or through the epoch it derives from.

## Open
- Whether the clause that a later box blocks an epoch over an unnamed fork is still needed, now that the duty blocks nearly all of those.
- An epoch that every side supersedes, each by an epoch naming a fork it does not, stays a head. Telling costs exponential work. It takes a keyset carrying a lowering its rotation would not carry, and what is taken under it is taken by sides that hold the epoch anyway.

## Costs, accepted by Tess
- A side that has not rotated since the fork cannot open at stores until it does. It can still fetch what it needs to catch up.
- A writer that has not heard of a fork has its stamps refused, as at any removal.
- A removed party with k rotations on distinct sides costs k walks per change of the grants.

## Rejected
- **A store takes one side**: with no order to go by it takes the backdater's.
- **The peer states its side**: every store learns each peer's trust set, and stores pulling from stores have none.
- **Rotations state their side**: the cap moves to the number of rotators, it shows sides, and a side with no rotator is unserved.
- **Trying only coherent sides**: parties a removed admin granted, removing each other, still give 2^k.

## What it costs today
Each change re-derives what every side reads by switching sides, judging the whole node and rolling back (cause checked). `Engine::readings_now` takes a trial switch per side of each fork. Its memo read everything the trial read, so any write moves it. A change costs sides times the whole node, where the node's own reading costs what changed. One step with a third fork made 310 derivations and 1,466 judgings of the whole node.

Replay of a slow world: `OSIS_FULL=1 OSIS_WORLD_START=79 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` (about 150 CPU-s). Likely the same: seeds 371393660113 and 352987838591.

Fix: keep each side's reading like the node's own, moved by what changed, once it is settled which sides there are. Add a test that counts judgements per delivered write under one, two and three forks.
