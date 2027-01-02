# A user's own writes vanish when a revoke takes their role
> Summary: A node that loses its role on a thing drops the user's own writes too, those it had sent to nobody among them. That holds where the revoke was of somebody else and a vouch brings the role back a little later. For Tess: may a node keep showing its user what they wrote?
> Priority: normal
> Tags: engine, api, tess-call

- **Put out for good.** Bob writes offline, was revoked meanwhile, and the write counts nowhere. A notification says so, and that it has to be made again, but Bob cannot read what it was: history shows only what every node would show.
- **Put out by mistake.** Alice revokes Bob, unaware that Bob had let Dave in. Carol's node had that grant and will vouch for it, but is offline. Dave's node hears the revoke, lets go of the thing and all Dave wrote, and says that access is lost. Once Carol is back Dave is in again, and reads of his own writes what another writer still in had received. What Dave had sent to nobody, or to Bob alone, is gone (no test has it).

**Cause**: lost access forgets everything, own writes too (notes/engine-lost-access.md; notes/principles.md, Revoked is never held).

**For Tess**: may a node keep its user's own unsent writes, unshown to anybody else and outside history, until the user discards them or is let in again? It bends "revoked is never held" for a user's own words alone. notes/studies/vouching.md (Unsent writes) advises it for the second case.
