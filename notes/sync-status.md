# Sync: status
> Summary: osis-sync's `status` module: when a commit counts as held elsewhere, caught up and complete passes, waits, when a node is stranded, when its own revoke is out.

Spec: spec/sync-status.md. Shape: the module doc of core/sync/src/status/mod.rs.

**Principle**: status says only what is true now, per unit, of the sources connected now. No word of a peer counts until its stream showed it.

- **Held elsewhere** is a durable mark beside each entry, set when a source is known to hold it (its stream showed the entry, or it reported taking it and did not say it lacks it), also by one that leaves in the same step. That a reader read past an entry says nothing: it reports before it has fetched the bytes. Where no other node may hold a write (every other actor on the thing has less than read), it counts as held. Otherwise a one-person account's home would hold every wait for good.
- **A complete pass**: every source caught up since it began. Peers with a record that are away are waited for up to `PASS_WAIT_MS`. A thing with no current key opened waits for any source, since a pass that heard nobody says nothing of a seal. A connected peer named the unit is waited for until it says whether it shares it.
  - A pass's place is in one order with arrivals, so one begun before an arrival never counts after it, whatever the clock says. After a restart every pass begins again, with what was left of its wait.
- **Waits**: `wait` asks afresh at each step and keeps nothing. So one that never ends with nothing due points at the delivering side: something judged once and not again. Never end a wait on what is not held. A wait on a thing runs to the caller's timeout while some other node may hold a unit carrying it and is not connected.
- **Stranded**: the engine says whether this node can read what it should. It counts once a pass begun after that was first judged has ended, and not while a commit shown without its seals is still asked for. Nothing is sent about it: every writer sees in the grants who lacks a seal.
- **Self-revokes**: a node that revoked itself keeps syncing until the revoke is out (spec/keys.md §12). Other nodes of the same account leave by the same commit, and are waited for until each holds it: those who stay no longer share with them, so only a leaver can tell another.
