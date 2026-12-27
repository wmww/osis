# A revoked party's writes show where nobody brings the revoke
> Summary: A revoke on an actor reaches a thing that actor has a role on only by its permissions unit, which a node holding both brings. Where the thing's readers are served by stores alone and no such node comes, the revoked party's later writes there go on counting.
> Priority: low
> Tags: sync, perm

Bob, with a role on M, wrote document D through M. He is revoked from M, and he writes D again. D's readers drop that write once M's permissions unit reaches them (spec/sync-judgement.md §2 Permissions units). If Bob was the only one who ever took D up, nobody holds both.

The same gap lets him read on: issues/revoked-party-reads-until-actors-rotate.md, 4. Nothing found closes it without a node holding both; having the revoker deliver it everywhere would make one node needed online.
