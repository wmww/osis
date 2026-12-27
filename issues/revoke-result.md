# A revoke does not say what it undid
> Summary: After a revoke neither API, CLI nor app says which of the revoked party's grants and revokes were discarded, so a user whose share or pairing was undone cannot know to redo it.
> Priority: normal
> Tags: api, perm, engine

Nothing vouches for a role write that the revoker had not received (notes/revoking.md). A node that holds such a write, received before it heard of the revoke, could report it in the revoke's result. Local only: nothing on the wire.

Open (notes/reference-models.md, paths 19): should the result also name the actors dropped by a lowering the revoked party made and the list keeps? Naming all that the revoke's list changed is one comparison of two readings, and needs no spec change.

Not checked since 1417dc4a6a.
