# What a node learns about data it cannot read
> Summary: The full list of what a node keeping a sync ID unread learns and what it must not, the padding and wrap costs, and an index of the choices elsewhere that keep the list this short (each with where its reason lives). The properties: spec/sync.md §2 Unread data and spec/sync-ids.md §2 What a sync holder learns; the leaks accepted: spec/sync-hostile.md §2. Neighbours: notes/sync-reasons.md, notes/sync-access.md, notes/networking.md (transport keys).

## Learns
- Of each thing it keeps unread: the tid, its sync ID and sync secrets (spec/sync-ids.md §2 What a sync holder learns).
- Overlaps between sync IDs (shared commit blobs and certificate copies; inbox, list and record blobs and per-sync-ID copies share nothing). Nesting only as far as overlap shows it.
- Blob counts, padded sizes, each blob's class (durable, ephemeral, relay-only), which entries carry a filler wrap (chunk, tree-node and page blobs), the delete-key commitments per level (which kinds of right may delete), expiry times, arrival times, deletions and pending deletion times.
- Which sync IDs one connection opens (so: holds a credential of), and client addresses.
- Which accounts and other things dial it: a dialer proves the things it acts for (its node thing, its account, link keys) to every key it chose to dial (spec/sync-opens.md §2), so the node links them to the sync IDs the connection opens; a node key only between nodes of one account.
- The roster bucket of each boxing commit's claim blocks (padded to a power of two with dummies, spec/sync-ids.md §3) and of a rotation commit, by its padded size; which claim keys open S toward it, and when.
- Which entries were deposited and when (a grant or a non-writer's write).
- Header-only lasting blobs: one more small stamped entry with no commitments close to a deletion it already sees (notes/sync-convergence.md).
- Whether a node keeps S, its path and its head moves, to a peer proving a role on S's thing, a removed one the node has not heard removed included (Head, HeadMoved; spec/sync-hostile.md §2). A peer knowing only S learns nothing of it (spec/sync-opens.md §4 What a request is answered).

## Does not learn
AKs, tids other than the things its dialers proved and the things it keeps unread, thing or aspect counts, authors, role grants, rosters, another account's node identities, retention bounds. What it deleted (a delete, an expiry, a replaced entry) it forgets: its store shreds every removal, so a later compromise of that node, even one that also holds the read secret, recovers no deleted wrap (notes/sync-reasons.md, Nodes; notes/local-store.md).

## Costs
- Padmé padding costs at most about 12% under 256 B, 6% up to 64 KB, 3% above; 1-4% on average.
- The wrap costs about 25% on a minimal commit, under 5% on typical edits. Chunk, tree-node and page entries carry a filler wrap (57 random bytes) that hides nothing; it could be dropped for those kinds (a wire change).
- Claims: 1,233 B per boxed role (a read holder two, a sync holder one) per holder per sync epoch in each boxing commit, padded to a power of two (spec/wire.md §5 Claim blocks).

## Choices that keep it so
- Delete-key commitments are blinded per blob, so a node cannot tell which blobs carry one author's or actor's deletes (notes/sync-reasons.md, Blob prefix).
- Opens gated by the head's credentials (spec/sync-opens.md §4 One open rule), refusals carrying a code alone, opens ending at a new sync key.
- Dummy claims are random bytes, as claims look to a node holding no claim key (spec/wire.md §5 Claim blocks).
- A node keeping S unread holds only its sync secrets and sync IDs for its thing: no roster, chain, `keys.0` or commit (spec/sync.md §3).
- The cursor key is random per log, so a wiped node invalidates old cursors and two nodes' logs are unrelated (notes/local-store.md, Node log).
- A node dials with an ephemeral transport key per connection, each QUIC dial on its own UDP socket, and listens under its one dialable key (spec/sync-transport.md §1, §3, §5).
- Wake-up push tokens, if built, must not link sync IDs (issues/push-wake-ups.md).
- Nodes may batch writes to blur timing (policy).
