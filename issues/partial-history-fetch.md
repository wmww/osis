# A node that stops short of old history
> Summary: A new node fetches newest first, but always everything. Not built: a limit on how far back a node goes, pages on demand, cheaper listing, and a node short of storage letting go of bodies. Each needs a reason from use first.
> Priority: low
> Tags: sync, api, performance

Tess: a holder that cannot read old content and one that chose not to fetch it may be the same state (issues/history-less-grant.md).

- **A limit** ("nothing older than"): such a node never counts as complete. So waits need another answer than a caught-up source, and its deletions must not wait for what it chose not to fetch.
- **Pages on demand** move a range to the front of the queue. Pointless until there is a limit.
- **Listing** shows every entry before the first body, 160 bytes each, most of the time spent checking stamps. Checking in batches would help.
- **Letting go of bodies**: a node short of storage keeps every body until a writer compacts. The state is the join of the bodies held, so dropping one loses its live writes. Ideas, none designed: a local snapshot that is no body, dropping only bodies whose writes are all dead, asking a writer to compact.

Not checked since 0b11fb0396.
