# A thing whose making fell keeps its roles
> Summary: A revoke may take the making of an actor, which no remaining admin had. The thing then keeps its roles on others' things, though nobody outside it is told who leaves it since.
> Priority: normal
> Tags: perm, spec, security, tess-call

Yan, an admin of M, makes M an actor, and T grants M a role. Xia, offline, revokes Yan from M. An admin of M who had the making vouches for it unasked, and nothing is lost. Where none had, the making falls, and M has no permissions unit (spec/sync-judgement.md §2 Permissions units):
- Bob, who holds T and not M, never hears that Yan was revoked, or whoever M's admins revoke later. He goes on serving them what M reads and taking their writes.
- Whoever does not hold M takes no role commit of T signed through it (spec/sync-store.md §3). An admin about to be revoked can bring this about with a second key.

It ends once an admin of M makes it an actor again, from then on.

**For Tess**: what M is on others' things until then. Today it keeps its roles (spec/permissions.md §1.5, spec/validity.md §1.4 Making; the one place in the code: osis-perm `Parts::acting`). notes/studies/vouching.md (For Tess) weighs two others, and advises that it has none until it is made an actor again.
