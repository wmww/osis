# Own writes held nowhere else when a role is lost
> Summary: A node whose role expired keeps its unsent writes for up to `ROLE_KEEP`, then drops them, though a peer that heard of a renewal would still take them. A node that leaves waits for nothing. The two rules disagree.
> Priority: normal
> Tags: sync, perm, keys-rethink

- **At the limit**: a node offline for 90 days past its `until` loses what it never sent (spec/keys.md §15). Fix if convenient: keep its own commits as it would in a blind store, to give to a peer that opens the unit later. Then the drop erases what the node read and nothing it wrote.
- **A leave** drops the thing after the pass in flight, unsent writes included (notes/sync-leave.md). If that difference is meant, say why in `life`, and move `leave::own_elsewhere` next to its one reader. If not, one rule for both.
