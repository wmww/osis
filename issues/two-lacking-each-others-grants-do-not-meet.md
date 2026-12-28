# Two that each lack the other's grant do not meet
> Summary: Two nodes with roles on an actor that each hold their own grant there and not the other's share nothing of it until a third node brings one of them the other's. Two who joined by a link do meet while either join is held by nobody else.
> Priority: low
> Tags: sync, perm

A dialer shows an actor only to one that shares a thing with it by the grants it holds, and shows its grant only to one its grants give a role (spec/sync-opens.md §2 Whom to show, §6 Show). One side lacking the grant is fine. A redeemer shows the link's L until its join is held elsewhere, and both hold L's grant.

What is left:
- Each join reached a third node, and not the same one. It ends once either meets one that holds both.
- A single-use link redeemed twice: the first join comes with L's leave, so nobody is shown as L any more. One of the two loses its role anyway. `links::race_flip` hands the join over by hand for this.
- A grant by hand, where the granter tells each side apart and neither the other.
- **Two that know no name of each other's**: a node of realm O and an outsider who knows it only under the name of its person's actor, where T is granted to O's actor. The locator or link that told of T carries the right name, which mends it where one was used.

Not studied since each side of a connection is one actor. Rejected: naming whom one deals with to every peer (against spec/sync-opens.md Properties); a redeemer keeping the seed longer.
