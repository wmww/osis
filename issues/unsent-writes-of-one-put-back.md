# Whoever an admin's revoke puts out for a while loses their unsent writes
> Summary: Dave, whom Bob let in, drops the thing as he hears that Bob was revoked, with what he had not sent. A vouch puts him back in, without those writes, though nobody revoked him.
> Priority: normal
> Tags: engine, tess-call

Alice revokes Bob from Org, unaware that he had let Dave write Doc. Carol's node had that grant and vouches for it, but is offline.
- **Meanwhile** Dave has no role, reads nothing, and is told that he lost access and that his own writes do not count. Where he hears of it by Carol's node, he never notices.
- **After** he is in and reads what another remaining writer had of his writes. What he had sent to nobody, or to Bob alone, is gone for good (osis `promises::whom_a_removed_admin_let_in_waits_for_another_admin`).

Cause: lost access forgets everything, own writes too (notes/engine-lost-access.md), whoever the revoke was aimed at.

**For Tess**: may a node keep the user's own unsent writes, hidden, until they discard them or are let in again, where the revoke was not of them? It bends "revoked is never held" (notes/principles.md) for those writes alone. notes/studies/vouching.md (Stories) advises it.
