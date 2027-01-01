# Alternatives to forks (rejected, or not now)
> Summary: Two designs in place of forks: admin rank, which a key that lies about its own past defeats, and lowerings published on a public chain, which needs internet access to revoke an admin. What each would give and cost.

Equal admins with no coordinator cannot do without forks (notes/forks.md, notes/convergence-design.md, What cannot all hold).

## Admin rank
Every admin grant carries a rank, and an admin touches only grants of actors it outranks, so admins of different rank never fork.

**Why not**: one key can equivocate about its own past: two backdated handovers, each omitting the other, and without a witness nothing tells the genuine one. So any key once senior can backdate a takeover, for ever. What is left is to forbid changing the senior admin, to let old admins lock or destroy, an external trust provider, or forks.

It may come back on its own merits: a hostile junior admin can make nothing senior to its own rank, which answers most of issues/recovery-design.md. The model found no failure in 300,000 worlds (`git show 296dcb546f:core/test/roles-model/src/paths/rank.rs`; its module doc has the rules). Beyond the obvious it needed: a re-rank to junior is a lowering, judged with its list; an author reaches only values junior to its own, for what a list voids and for what a write restores; an applied verdict never lands on an actor that outranks its author.

## Admin lowerings on a public chain
Writes lowering a grant that gave `admin` go on an existing public chain and count only from there, ordered by block and not by `ts`. All else stays as it is. No forks and no double-spend, so adminship can be transferred for good.

**Why a batched root does not do** (post only a Merkle root of lowering hashes): an admin H grants admin to a second identity C, and anchors the hash of C's revoke of H without showing it. H then transfers the thing to B, who sees no earlier lowering. H reveals C's, which precedes, and B's transfer is void. So every admin lowering must be publicly readable on the chain and indexed by the thing. Each publishes 200 to 400 bytes: `hash(tid)`, the lowered grant, the new role, a signature, the signed grants authorizing its author, and the IDs of the grants its list keeps, so a buyer traces every surviving admin.

**Costs**: internet access to revoke an admin, and to confirm a transfer; a long-lived system coupled to one chain; whoever knows a tid sees when its admins are lowered; two admins revoking each other race, and one may pay to land first; a revoke behind an actor is a succession, whose order the chain would have to give too.

**Rejected**: payment channels (locked money); blind witnesses (a thing trusts one witness not to collude); bonds against equivocation (punish a fork, do not prevent it).
