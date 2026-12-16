# Sync: leave
> Summary: osis-sync's `leave` module and the engine's `released`: what a node syncs, and the one wait before a unit stops and a released thing is forgotten.

Spec: spec/sync-set.md §3.

**Principle**: a thing goes when its last reference goes, after one pass over the sources connected then. Nothing waits for an absent peer, not even for the node's own writes to be held elsewhere: rows would stay for a peer that may never return. Only the node's own self-removal keeps a unit synced until it is out (spec/keys.md §12 By its own self-removal).

## What this node syncs
One value, written by `leave` alone: the sync set, and each unit that left it while it waits. Every other module follows that value, so a waiting unit is served and judged as before, with no case of its own anywhere. `leave` settles first in each round.

## The wait
A pass over the connected sources, begun after the unit left, or none while it has no source. Not a complete pass: that would wait an hour for recorded peers that are away, and a removed node would keep and serve the unit meanwhile.

A loss of read waits the same pass: it may bring what undoes it. A copy a removal lets the node keep is judged with every actor lost beside it, so the order they are acted on in does not matter.

## Stopping
- The thing is released, the unit's rows are shredded, and it is no longer synced. The engine first drops what only those entries carried, so a crash in between does both again.
- **Release** (`Engine::released`) forgets the things by the same code as lost access. Commits left with no part go; others keep their other parts. Nothing is marked: held again, it is fetched again.

Nothing here is durable: a restart begins each wait afresh. A start follows the whole sync set before judging anything to have left.
