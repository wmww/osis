# A role commit too large for one message is told to nobody by Ended or Show
> Summary: A revoke whose list, or a grant write whose pages, do not fit one message reaches a party that shares nothing of the thing without them, so it is never taken: whoever it revoked is not told, and two nodes that meet by it do not.
> Priority: low
> Tags: sync, perm

Ended and Show (spec/sync-opens.md §6) carry a commit's linked blobs in its own message. `MAX_MESSAGE` holds a list of about 270,000 commits, `MAX_LIST_BYTES` allows more. Past it `pages` (core/sync/src/opens/show.rs) sends the commit without its blobs. By the units of a thing such a commit travels.

Direction: blobs follow in later messages, the receiver keeping the commit pending until the Show ends, with a bound on what a stranger can make a node keep so. Or drop the cap and read lists by seeking (issues/revoke-list-cost.md).
