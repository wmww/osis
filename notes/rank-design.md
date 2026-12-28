# Admin rank (not built)
> Summary: A design modelled and not built: every admin grant carries a rank and an admin touches only grants of actors it outranks, so admins of different rank never fork. Kept because rank does not solve double-spend, so it is not the answer to forks; what its model showed it needs, should it come back for recovery.

## Why not
Rank makes conflicts between different admins deterministic, but one key can equivocate about its own past: two backdated handovers, each omitting the other, and without a witness nothing tells the genuine one from a fabricated one. So any key once senior can backdate a takeover, forever. The choices are: changing admin made permanently impossible (rank alone); old admins keeping the power to lock or destroy; forks; an external trust provider (ruled out). Forks are the design (notes/forks.md).

It may come back on its own merits: a hostile junior admin can make nothing senior to its own rank, which answers most of issues/recovery-design.md. The most senior key takes the thing, so it is kept offline.

## The design
- An admin grant carries a rank, 0 the most senior; a mint admin and a record's key are 0. A write may lower, revoke or re-rank only a grant whose actor its author outranks, or its own, to a junior rank. An admin grants up to its own rank; the default is its rank + 10, so whom you add you can revoke.
- One commit may grant another at its author's rank and lower its author: the way to put a recovery key above oneself.
- Through a thing H, a party's rank on T is H's grant's rank. Equal ranks with nothing senior are permanent peers.

The model found no failure in 300,000 worlds (`git show 296dcb546f:core/test/roles-model/src/paths/rank.rs`; its module doc has each rule's control). What it needed beyond the obvious: a re-rank to junior is a lowering, judged with its list; an author reaches only values junior to its own, for what a list voids and for what a write restores; an applied verdict never lands on an actor that outranks its author.
