# Two that each lack the other's grant do not meet
> Summary: Two nodes with roles on an actor that each hold their own grant there and not the other's share nothing of it until a third node brings one of them the other's. Two who joined by a link do meet while either join is held by nobody else; what is left is joins that reached different third nodes, and the single-use race.
> Priority: low
> Tags: sync, perm

A node names K, and K's permissions unit, only to a peer it may name a thing to that reaches K (spec/sync-opens.md §4 Naming), and shows its grant only to one its grants give a role (§6 Show). So of two that each lack the other's grant neither says anything of K. One side lacking it is fine: the other names it K's unit.

**A link's joiners meet by its key.** A redeemer proves L until its join is held by another node (spec/links.md §2 Redeem), and both hold L's grant. So two that joined apart, each join held by nobody else, share K at once (`links::two_that_joined_apart_meet_by_the_links_key`, osis-sync).

What is left:
- **Each join reached a third node, and not the same one.** Wim's came to Alice's laptop and Bob's to her phone, both forgot the seed, and the laptop and the phone have not met. It ends once either meets one that holds both.
- **A single-use link redeemed twice.** The first join comes with L's leave, so by the winner's grants the other proves nothing. One of the two loses its role anyway. `links::race_flip` hands the join over by hand for this.
- A grant by hand to an actor or a node, where the granter tells each side apart and neither the other.

**Options**, none without a new mechanism or a wider leak:
1. A node names K's unit to every peer, as beside a wanted thing. It tells each peer the address of every actor it acts through, the same towards all, which spec/sync-opens.md Properties (What a peer learns) forbids.
2. A redeemer keeps the seed longer. It would act as L for good, which the redeem forbids, and it does nothing for the other two.
3. **Blinded names**: each side sends, for each actor it acts through, a hash of its address keyed by the connection's pair key. A peer that knows K's tid sees that this node acts through K, which K's unit says to it anyway; any other learns their number alone. It costs one hash an actor each connection and one more message. The one to build, if this is met in practice.
