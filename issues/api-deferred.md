# API pieces not built yet
> Summary: What an app cannot do with the `osis` crate yet, with the way round it. Nothing on the wire depends on these.
> Priority: low
> Tags: api

- **Queries**: list or search what a container holds. Apps now read its references and then every target, at a cost per change that grows with the list. Design first: filters, indexes, live results, text search. A first step would be one filter by container, sorted by time, in pages, kept live by changes in its closure. Thin clients need it most.
- **Restoring deleted text, cut and paste**: deleted text has no visible range, so the API needs a clipboard handle: `cut(range)`, `paste(clip, at)` (osis-crdt has `Op::Paste`). Meanwhile: undo.
- **Reading a link without an account** (`open_link`). Meanwhile: redeem it.
- **Typed path builders** from generated code, and a serde layer.
- **A browser build**: the synchronous API over a store in a worker.
- **Streaming a huge value in**: it is read into memory before the commit.
- **What is not held elsewhere yet**, as a count in status. Meanwhile: `wait_synced`.
- **Pairing without carrying texts by hand.**
- **Who removed this node**: the lost-access notification names only the thing.
