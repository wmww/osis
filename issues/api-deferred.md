# API pieces not built yet
> Summary: What an app cannot do with the `osis` crate yet, with the way round it. Nothing on the wire depends on these.
> Priority: low
> Tags: api

- **Queries**: list or search what a container holds. Apps read its references and then every target, at a cost per change that grows with the list. A first step: one filter by container, sorted by time, in pages, live. Thin clients need it most.
- **Restoring deleted text, cut and paste**: deleted text has no visible range, so the API needs a clipboard handle: `cut(range)`, `paste(clip, at)`. The handle names the elements cut (dots). A paste that keeps them, so that edits made to them elsewhere follow, is a move of their slice of the placement and an undelete with their chars. It holds only while they are held with their chars, still lie in the clipboard's order and have no other visible text between them; else the text is inserted anew. Hidden elements may share a record with them, so they are looked up by element, never by record. Meanwhile: undo.
- **Reading a link without an account** (`open_link`). Meanwhile: redeem it.
- **Typed path builders** from generated code, and a serde layer.
- **A browser build**: the synchronous API over a store in a worker.
- **Going through a collection too large to read**: past the read limit `get` is `TooLarge`, and `path` needs the key or the index, which nothing lists. So a tool that copies all a node holds cannot copy one. A reading of a map, set or list in pages would do, live as any read.
- **Streaming a huge value in**: it is read into memory before the commit.
- **A count in status of what is not held elsewhere yet**. Meanwhile: whether all of it is (`status`).
- **Pairing without carrying texts by hand.**
- **Who revoked this node**: the lost-access notification names only the thing.
- **What a revoke undid**: nothing says which of the revoked party's grants and revokes fell with it (notes/permissions.md, When a role ends), so nobody knows to redo them. Vision asks for nothing here.
