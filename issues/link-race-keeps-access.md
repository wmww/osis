# The single-use link race keeps the losing redeemer's access
> Summary: spec/permissions.md §3 Lost access and No secret taken back keep what a voided single-use redemption would give until L's explicit removal. The general "a box held before its roles give them gives them once they do" rule already restores it, so both clauses can go at the price of the race loser dropping and fetching again.
> Priority: low
> Tags: perm, spec

Guessed (spec reading).

What it patches: two concurrent redemptions of a single-use link each remove L's own grant and grant a joiner as L. The one ordered first voids the other's grant until the sharer's explicit removal of L (spec/permissions.md §7 Finalized), whose frontier may name it and so make it stand. Without the clauses, the loser would drop K's secrets and units (Lost access) and then regain its role at the finalize.

Proposed rule: none special. The loser loses access as any voided grant does. If the finalize's frontier names its grant, the grant stands and the boxes the redemption sealed to the joiner give their secrets ("a box held before its roles give them gives them once they do", No secret taken back). The joiner's strongs to K, written in its own transaction, keep K followed as a stub meanwhile, so the finalize reaches it.

Deletes: the race bullet in Lost access, "or an unfinalized link race (above) keeps what reaches the thing" in No secret taken back, and the code and tests behind them. Cost: in a rare race the loser drops K's and the target's units and fetches them again (notes/principles.md, Rare paths may be brute force). To check first: the redeemer's "link has ended" stop (L's grant shown removed) makes it forget the seed. That is fine once the joiner holds the grant, but confirm that no route back needs the seed.
