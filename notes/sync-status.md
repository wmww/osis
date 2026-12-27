# Sync: status
> Summary: osis-sync's `status` module: when a commit counts as held elsewhere, caught up and complete passes, waits, when a node is stranded, when its own revoke is out.

Spec: spec/sync-status.md. Shape: the module doc of core/sync/src/status/mod.rs.

**Principle**: status says only what is true now, per unit, of the sources connected now. No word of a peer counts until its stream showed it.

## Held elsewhere
A durable mark beside each entry, set when a source shows or reports it.
- Where no other node may hold a write (every other actor on the thing has less than read), it counts as held. Otherwise a one-person account's home would hold every wait for good.
- A source that reports and leaves in one step still counts.
- Not counted: a body a source dropped under a snapshot before showing it (issues/sync-unbuilt.md).

## Caught up and passes
- **A complete pass**: every source caught up since it began. Peers with a record that are away are waited for up to `PASS_WAIT_MS`. With no source it waits only on those; a thing with no current key opened waits for any source, since a pass that heard nobody says nothing of a sealed key. A connected peer named the unit is waited for until it says whether it shares it.
- A pass's place is in one order with arrivals, so one begun before an arrival never counts after it, whatever the clock says.
- After a restart every pass begins again, with what was left of its wait.
- Its end runs the engine's duties (re-seals) only where the engine wanted the pass.

## Waits
`wait` asks afresh at each step and keeps nothing. So one that never ends with nothing due points at the delivering side: something judged once and not again. Never end a wait on what is not held.

A wait on a thing runs to the caller's timeout while some other node may hold a unit carrying it and is not connected.

## Stranded
The engine says whether this node can read what it should. It counts as stranded once a pass begun after that was first judged has ended, and not while a commit that was shown without its sealed keys is still asked for. Nothing is sent about it: every writer sees in the grants who lacks a sealed key.

## Self-revokes
A node that revoked itself keeps syncing until the revoke is out (spec/keys.md §12). Other nodes of the same account leave by the same commit, and are waited for until each holds it: those who stay no longer share with them, so only a leaver can tell another.

Costs: a store's count of lacking entries is taken again whole at each change (issues/derived-state-recomputed.md).
