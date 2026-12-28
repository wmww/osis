# A revoked party's writes show where nobody brings the revoke
> Summary: A revoke behind an actor reaches a thing the actor has a role on only as the succession in its key unit, which a node holding that brings. Where the thing's readers are served by stores alone and no such node comes, what the revoked party writes there goes on counting.
> Priority: low
> Tags: sync, perm

Bob, with a role on Org, wrote document D as Org's actor F. He is revoked from Org, and F's keys are replaced. With the keys he had he writes D again. D's readers take that until F's succession reaches them (spec/sync-judgement.md §2 Key units). If Bob was the only one behind F who ever took D up, no node holds both D and the newer keys.

Nothing found closes it without a node holding both; having the revoker deliver it everywhere would make one node needed online. The same gap lets him read on: issues/revoked-party-reads-until-actors-rotate.md, 4.
