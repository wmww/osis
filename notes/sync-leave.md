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
- The thing is released, the unit's rows are shredded, and it is no longer synced. The engine drops what only those entries carried. For one thing all of it is one step, so it lands whole.
- **Release** (`Engine::released`) forgets the things by the same code as lost access. Commits left with no part go; others keep their other parts. Nothing is marked: held again, it is fetched again.

Nothing here is durable: a restart begins each wait afresh. A start follows the whole sync set before judging anything to have left. Content held outside the node closure as the store opens is of a thing that left (`closure::settle`), and waits again.

## So much a step
**Principle**: a step's work may follow what one reply brings, never what a removal reaches. Leaving is where the two part, so `leave` bounds it (`Policy::let_go`): what is over that bound stays due, and the node wakes again at once.
- It bounds everything after it, since each module acts on what `leave` lets go of. No other module's loop is cut: a step still ends with every module settled, so what `status` says at its end holds.
- Between two such landings a thing not let go of is one still waiting for its pass: in the sync set, served and judged. That needs no state of its own, so a start goes on from any of them.
- A thing and its unit go in one landing. Else the entries left would have the thing fetched again.
- A commit on several things lets go of each one's parts as that thing goes.
- A step reads what it lets go of. The units synced and the things that left are told by feeds, never listed whole. Two cheap walks in memory go over all that still waits: `Effects::due` over those with no room yet, and the passes `leave` wants (`passes_wanted`). What still grows is with the things one account holds (issues/work-grows-past-change.md, An account's things read whole).
- **Not bounded**: one thing with a long history, a retained copy's end (`Engine::lose` takes all that are due), and what the engine does in one transaction: a purge or an expiry reaching much (issues/engine-transaction-as-large-as-its-reach.md).
