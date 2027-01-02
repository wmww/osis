# Links
> Summary: Links and locators: what a link is (its actor L, the seed thing, the link text), redeeming it, joiners, ending a link, locators.

**Principle:** a link is an actor L granted on the target with may-grant, whose keys come of the seed in the link's text; redeeming is a may-grant grant by L.

## Properties
- **Ordinary parts**: a link adds no rule to judging: L is an actor, a join a may-grant grant, an end a revoke.
- **Bounded**: whoever holds a link's text reads the target and may add actors to it up to the link's role; it lowers and revokes no one but L.
- **Ends**: once a node ended the link, no join stands that this node had not received, and nobody but an admin of the target adds an actor by it. Those who joined keep their grants.
- **A locator gives nothing**: it finds a thing for a node that already has a role on it, or for anyone where the public does.

## 1. Link
- **L** is the actor whose record and one key come of the link's 32-byte seed (spec/wire.md §10), with a grant on the target at the link's role r, read or above, and the may-grant flag. To others on the target it is an actor with nothing behind it, as its record shows (spec/actors.md §1).
- **The seed thing** keeps the seed for the sharer: a thing whose aspect `link.0` holds the seed, the target, single use and the end date, where it has one. It is held by a strong of the thing the link is **kept on**, one of the sharing node's choosing (such as a home, notes/accounts.md), and minted with the actor the node writes that as.
- The sharer makes these in one storage transaction.
- **Link text** (spec/wire.md §10) encodes the seed, the target's tid, the end date, single use, and the link's peers.
- **End date**: from then on no redeemer joins by the link (§2), and a node that holds the seed ends it (§4). It is the sharer's word, no part of any grant, and never changes: a link to last longer is a new one.
- **Single use**: the join is followed by L's self-revoke, a second role commit in the same transaction (spec/permissions.md §2.3).

## 2. Redeem
- **First contact**: the redeemer dials each of the link's peers and seeks its name there, shows L (spec/sync-opens.md §2), asks for the target, and is served as any actor with a role on it is. A link without peers works only through peers the redeemer already connects to.
- **Redeem**, for a thing the redeemer writes, which the target is to be **held from**, and the **joiner**, the actor it writes that thing as:
  1. Derive L from the seed, and as L take the target's grants, keys and content.
  2. Wait until the held role commits show L's grant; grant nothing without it.
  3. As L, on the target, grant the joiner role r by a may-grant grant, with its seals.
  4. In the same transaction write a strong to the target in the `holds.0` of the thing it is held from, unless a strong in the node closure reaches it already (being followed as the link's, spec/sync-set.md §4, is not enough).
- **Joined once**: for a joiner whose role on the target by a grant is at least the link's, whichever node made it, a redeem is done at once, and one under way stops.
- **The seed** is kept until another node holding the target holds the grant, the redeemer showing L to the link's peers until then, and SHOULD be discarded then.
- **Kept peers**: once its join is held, the redeemer keeps the link's peers as addresses to dial (spec/sync-opens.md §1 Where to dial) while a strong in the node closure names the target.
- **The link has ended**, and the redeemer MUST NOT join, when its end date has come by the redeemer's clock, or when held role commits, or what a peer answers of an ended role (spec/sync-opens.md §6), show L's grant revoked.
- **A redeemer not joined** within a time of its node's choosing (local policy), or by a link that has ended, stops and forgets the seed; redeeming the link again starts afresh.

## 3. Joiners
- **A joiner** has a grant of its own on the target, which outlasts the link. That L made it says by which link it came, to those who read the target's role commits.
- **Lowering a joiner**: a revoke of a joiner by an admin that holds the link's seed, or a lowering that leaves it less than the link's role, whatever grant it had since, ends a link that still works: it revokes the link's adders (§4) in the same commit, with one rotation, as the joiner may still hold the seed. The other joiners stay; a new link is a new L. An admin without the seed cannot tell L from any other actor that may add others, and ends nothing.

## 4. Ending a link
A link ends when nobody but the target's admins may add actors by it; the explicit revoke that ends it decides which joins stand.
- **The link's adders**: L, and every actor granted with the may-grant flag by L or by another adder, whose grant has had no explicit revoke since: whoever holds the link may hand L's flag on (spec/permissions.md §2.3 May-grant grant).
- **Ending revoke**: one explicit revoke (spec/permissions.md §2.3) of L and all its adders, in one commit. Of the grants the adders made, those its list names stand, and the others fall (spec/validity.md §1.4). It removes the strong to the seed thing from what the link is kept on in the same transaction, so that goes too (spec/sync-set.md §3).
- **Who and when**: an admin of the target that holds the seed may write it at any time. It MUST write it unasked once the link's end date has come by its clock, or L has revoked itself, while any of the adders has had no explicit revoke since, and where all had, by an admin without the seed (spec/permissions.md §2.5), let the seed thing go alone; but only after a complete pass of the target's units (spec/sync-status.md §1) begun once it was due, however long that takes.
- An implementation MUST tell whoever revokes a node of an account which of its links still work, as that node may have kept their seeds, and let any node with admin on the target end them.

## 5. Locators
- A **locator** (spec/wire.md §10) names a thing and where to find it; it holds no secret. It says whether the public read the target where it was made: whoever redeems one that says so shows the public to its peers (spec/sync-opens.md §2 Whom to show), and is known to none of them. One made by a node that has the target as the public alone names the nodes in the thing's own dial list, not itself. **Redeeming** it, for a thing to hold the target from, dials its peers and, unless the node closure holds the target already, wants it (spec/sync-opens.md §4 Wanted).
- It **reaches** the target once the node has a role on it, the public's counting. The node then writes a strong to it in that thing's `holds.0`, unless the node closure holds it, and nothing else.
- Once the node closure holds the target, the node keeps the locator's peers as a link's (§2 Kept peers).
- A locator that does not reach its target stops as a redeemer does (§2 A redeemer not joined), except one to the thing its node root's `settings^.0` names (spec/sync-set.md §1 Settings): that one is followed until the node closure holds it.
