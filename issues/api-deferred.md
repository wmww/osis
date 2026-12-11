# API pieces not built yet
> Summary: What an app developer cannot do with the `osis` crate yet, and the workaround: list or search things (read a container's references and every target), typed path builders, a browser build, restore deleted text or cut/paste it (undo), read a link without an account (redeem it), stream a huge value in (it is read into memory), see writes not yet held elsewhere in status (`wait_synced`), pair without carrying the texts by hand. Client conveniences; nothing on the wire depends on them.
> Priority: low
> Tags: api

No failing test: these are missing calls (the CLI's `op ... undelete` reports not built).

- **Queries** (`query(in, with, order, page)`): need local rebuildable indexes per aspect (notes/local-store.md) and a live result over the dispatcher; a design pass first (which filters and indexes, live counts, text search; backlinks set the paged-and-live shape). Apps read a container's references plus each target meanwhile (O(items) per change); `Osis::created(t)` gives a sort time. A minimal first step: `query(in, with, order Time, page <= QUERY_PAGE) -> Live`, a local scan dirty only on changes in the container's closure, an incremental page per change, through the client port as a Sub (`MAX_QUERY_SUBS`); CLI `ls`; count the work at 10^4 items.
- **`undelete` and text cut/paste**: a deleted text range is named by its elements' dots, which no visible range reaches, so an API needs an opaque clipboard handle remembered across edits (`cut(range) -> Clip`, `paste(clip, at)`: a move plus undelete when the clipboard still matches, notes/crdt.md; osis-crdt's `Op::Paste` exists). Workaround: undo.
- **Bearer `open_link`**: read-only use of a link without an account; likewise the anonymous-writing conveniences.
- **Typed path builders** from codegen, and a serde layer `Value <-> app types` as a convenience.
- **Browser build**: the synchronous API over a worker-backed store (SharedArrayBuffer + Atomics.wait).
- **Streaming writes**: `set_stream` reads the value into memory before the commit; a chunk tree built while reading needs the commit's framing (header blind, expiry) known up front.
- **Pending count** in status: how many own commits are not yet held elsewhere per thing; sync's `status` knows held elsewhere per commit (spec/sync-status.md §2), the API shows only whether a thing is synced.
- **Pairing over a direct connection**: pairing is three texts the caller carries (osis-account `offer_pairing`/`pair`); no convenience listens on a transport and carries them itself.
- **Who removed this node**: the `lost_access` notification names only the thing, so a node's removal looks to it like a silent lockout; it should say who removed the node and when.
