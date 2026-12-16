# Grants without history: what is left
> Summary: A grant from now on (osis `GrantOpts::reads`, notes/history-less-grant.md) works on the thing itself. Through a holder the newcomer may still read a thing's whole past. The design for that, and what is missing in the engine and in sync.
> Priority: normal
> Tags: security, spec, perm, keys, crypto, engine, sync, keys-rethink

## Through a holder
N is granted G without history, and G holds a role on T. Where T's epochs derive from G's, N reads T's present only. Where they are random, T finds its box to G stale, rotates, and that rotation's history box gives N all of T's past. So what N reads depends on how T's keys are kept, against "Same thing, other cost".

It also changes later: a thing read derived goes random when anyone outside G is granted it, and N then reads the past from before it joined.

**Design**, to model first (the retired NoHistory.tla is a start, `git show c4f50a4a23^:core/test/tla`):
1. G's keyset from such a grant is marked as one without history, and believed only if its commit really is such a grant by an admin, carried with it.
2. T seals to that keyset, or a later one, only in a rotation that itself starts anew, never by a grant or a re-seal at an older epoch.
3. So the rotation T owes is one without history. G's earlier keysets keep their boxes, so its other members keep the past.
4. T's keyset is then marked too, and so on for what T holds.

Cost: a snapshot per aspect of T for each such join. Grants without history are already a tenth of the keys code, and this would double it. Tess: wanted, not for the alpha.

## Engine
- **Certificate copies from before the grant** are wrapped under an old read epoch, so the newcomer cannot judge old writes by them. Fix: copies under the roles secret, once checked that they show nothing new.
- **A default per thing** for whether grants give history.
- **Expiring values**: one snapshot per distinct expiry, and every held one decoded at each snapshot write.

## Sync
- The newcomer must fetch role commits from before its grant wherever they lie in the log. Untested where the author is no contact.
- A body from before the grant that must be logged again is not, as no epoch fits both newcomer and others.
- It fetches old content it cannot open, for nothing (issues/partial-history-fetch.md).

Not checked since 83f4478f82.
