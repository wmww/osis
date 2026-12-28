# Two that each lack the other's grant do not meet
> Summary: Two nodes with roles on an actor that each hold their own grant there and not the other's share nothing of it until a third node brings one of them the other's. Two who joined by a link do meet while either join is held by nobody else.
> Priority: low
> Tags: sync, perm

A node names K, and K's permissions unit, only to a peer it may name a thing to that reaches K (spec/sync-opens.md §4 Naming), and shows its grant only to one its grants give a role (§6 Show). One side lacking the grant is fine: the other names it K's unit. A redeemer proves the link's key L until its join is held elsewhere, and both hold L's grant (osis-sync `links::two_that_joined_apart_meet_by_the_links_key`).

What is left:
- Each join reached a third node, and not the same one. It ends once either meets one that holds both.
- A single-use link redeemed twice: the first join comes with L's leave, so the other proves nothing. One of the two loses its role anyway. `links::race_flip` hands the join over by hand for this.
- A grant by hand, where the granter tells each side apart and neither the other.

The one to build, if this is met in practice: **blinded names**. Each side sends, for each actor it acts through, a hash of its address keyed by the connection's pair key. A peer that knows K's tid sees that this node acts through K, which K's unit says to it anyway; any other learns their number alone. Rejected: naming K's unit to every peer (tells all peers the same addresses, against spec/sync-opens.md Properties); a redeemer keeping the seed longer.
