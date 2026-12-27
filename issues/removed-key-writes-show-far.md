# A revoked party's writes show where nobody brings the revoke
> Summary: A revoke inside an actor reaches a thing above it only by the actor's permissions unit, which a node holding both brings. Where the thing's readers are served by stores alone and no such node comes, the revoked party's later writes there go on counting.
> Priority: low
> Tags: sync, perm

Bob, a member of Team, wrote document D through Team. Team revokes him, and he writes D again. D's readers drop that write once Team's permissions unit reaches them (spec/sync-judgement.md §2 Permissions units). If Bob was the only one who ever took D up, nobody holds both.

The same gap lets him read on: issues/removed-party-reads-until-actors-rotate.md, 4. Nothing found closes it without a node holding both; having the revoker deliver it everywhere would make one node needed online.
