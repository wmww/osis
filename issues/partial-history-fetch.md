# A node that stops short of old history
> Summary: A new node fetches newest first, but always everything. Not built, each needing a reason from use first: a limit on how far back a node goes, pages on demand, cheaper listing, a node short of storage letting go of bodies.
> Priority: low
> Tags: sync, api, performance

Tess: a node that cannot read old content and one that chose not to fetch it may be the same state (issues/history-less-grant.md).
- **A limit**: such a node never counts as complete, so waits need another answer than a caught-up source, and its deletions must not wait for what it chose not to fetch. Pages on demand are pointless without it.
- **Listing** shows every entry before the first body, 160 bytes each, most of the time spent checking stamps: check in batches.
- **Letting go of bodies**: the state is the join of the bodies held, so dropping one loses its live writes. Undesigned ideas: a local snapshot that is no body, dropping only bodies whose writes are all dead, asking a writer to compact.

Not checked since 0b11fb0396.
