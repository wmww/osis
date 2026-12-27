# A role commit too large for one message is told to nobody by Ended or Show
> Summary: A removal whose list, or a grant write whose pages, do not fit one message reaches a party that shares nothing of the thing only without them, so it is never taken: whoever it removed is not told, and two nodes that meet by it do not.
> Priority: low
> Tags: sync, perm

Ended and Show (spec/sync-opens.md §6) carry a commit's linked blobs in the commit's own message (spec/wire.md §11.2). `MAX_MESSAGE` holds a list of about 270,000 commits; `MAX_LIST_BYTES` allows more. Past it `pages` (core/sync/src/opens/show.rs) sends the commit without its blobs. The receiver then waits for them, carried by nothing, and drops the commit.

By the units of a thing such a commit travels: each blob is an entry of its own.

**Direction**: let blobs follow in later messages, the receiver keeping the commit pending until the Show ends. It needs a carrier for that time (spec/commits.md §4 Pending storage) and a bound on what a stranger can make a node keep so. Or drop the cap and read lists by seeking (issues/removal-list-cost.md).
