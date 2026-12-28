# Chain-anchored admin lowerings (proposal)
> Summary: Unscheduled proposal: no admin forks and no double-spend, by publishing admin lowerings on an existing public chain. Recorded in case osis later trades offline admin revokes for fork-free ownership transfers.

It relaxes one thing: internet access is needed to revoke `admin` on a thing, and to confirm a transfer is final. Anyone may run a service, a thing is coupled to none, and a service stays cheap.

**Why a batched root does not do** (post only a Merkle root of lowering hashes): an admin H runs its own service, grants admin to a second identity C, and anchors the hash of C's revoke of H without showing it. H then transfers the thing to B, who sees no earlier lowering. H reveals C's, which precedes, and B's transfer is void. So **every admin lowering must be publicly readable on the chain and indexed by the thing**.

## The design
Only writes lowering a grant that gave `admin` go on the chain; content, grants and lower roles stay as they are. Each publishes 200 to 400 bytes, by one ownerless logging contract on a low-fee chain, and counts only from there, ordered by block and position rather than by its `ts`:
- `hash(tid)`, the lowered grant, new role, signature, and the hash of its list.
- **The signed grants authorizing its author**, so a reader tells real ones from spam without trusting anyone.
- **The IDs of the grants its list keeps**. A lowering drops every grant it does not name, so a buyer traces every surviving admin: each is still active, or named in an earlier lowering, where a withheld grant shows.

A grant adding a lowered actor again names the lowering it follows.

**Services** are replaceable: relayers submit (a node checks that its lowering landed), indexers answer "all lowerings for these hashes up to block B". An indexer can lie only by omission; two or three together, or one's own, expose that.

## What it gives and costs
- **Goes**: forks: trust sets, sides, `choose_side`, stores serving every side.
- **Chain coupling**: a long-lived system needs a way out if that chain stalls, forks or becomes expensive.
- **Metadata**: whoever knows a tid sees when its admins are lowered, and keys reused across things become linkable.
- **Front-running**: two admins revoking each other still race, and one may pay to land first. A transfer is safe, as the recipient waits for finality.
- **Actors**: a revoke behind one is a succession, whose order the chain would have to give too.

**Rejected**: payment channels (need fungible balances and locked money); blind witnesses, or statechains (couple a thing to one witness, and trust it not to collude); bonds against equivocation (punish a fork, do not prevent it).
