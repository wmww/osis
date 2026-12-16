# A removal does not say what it undid
> Summary: After a removal neither API, CLI nor app says which of the removed party's grants and removals were discarded, so a user whose share or pairing was undone cannot know to redo it.
> Priority: normal
> Tags: api, perm, engine, keys-rethink

Nothing vouches for a role write that the remover had not received (notes/removal.md). A node that holds such a write, received before it heard of the removal, could report it in the removal's result. Local only: nothing on the wire.

Open (notes/reference-models.md, paths 19): should the result also name members dropped by a lowering the removed party made and the list keeps? Naming all that the removal's list changed is one comparison of two readings, and needs no spec change.

Not checked since 1417dc4a6a.
