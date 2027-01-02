# Two nodes that each lack the other's grant do not meet
> Summary: Two nodes that may both act as one actor, or both read one thing, share nothing of it while each holds its own grant there and not the other's. It lasts until a third node brings one of them the other's.
> Priority: low
> Tags: sync, perm

Each side of a connection shows one actor, and only to a peer that shares a thing with it by the grants it holds (spec/sync-opens.md §2 Whom to show, §6 Show). One side lacking the grant is fine. Two who joined by the same link meet too, as each goes on showing the link's actor until its join is held elsewhere.

What is left:
- Each join reached a third node, and not the same one. It ends once either meets one that holds both.
- A single-use link redeemed twice: the first join ends the link, so nobody is shown as its actor any more. One of the two loses its role anyway. (`links::race` hands the join over by hand for this.)
- A grant by hand, where the granter tells each side apart and neither of the other.
- Two that know each other's nodes under other actors than the one that T is granted to. The locator or link that told of T carries the right name, which mends it where one was used.

Rejected: telling every peer whom one deals with (spec/sync-opens.md, Properties); a redeemer that keeps the link's seed longer.
