# Readers of two sides of a fork share nothing, so neither gets the other's later role commits
> Summary: Where a reader stands on one side of a fork, the admin removed on it has no role there, so the two share nothing of the thing. The reader holds only the role commits that admin shows it once, and gets the rest when it takes that side. Every node of a side holds the same, but not all there is.
> Priority: normal
> Tags: sync, spec, tess-call

Admins a and b of T remove each other apart; reader c holds b's removal first. a then makes 12 grants on T. Once all are connected and quiet, b and c hold 1 of them, at each of ten seeds (test `forks::switching_sides_fetches_what_the_new_side_makes_valid`). Taking a's side, c gets all 12.

**Cause**: checked against the text. A reader judges a peer's role by its own reading (spec/sync-opens.md §3), names T only to a peer with a role there, and a unit is shared only while both name it (§4). What a is refused it answers with a Show, once a connection: what gives it its role (§6). So no judgement of what to take reads the side (spec/validity.md §1.9): the grants are never offered. Where a blind store holds T, it serves both sides and each hears all through it.

**What follows**: a side can be taken in full only with somebody of it connected.

**The choice**: leave it, or have a reader share T's role entries with whoever may have a role on some side (spec/validity.md §5.3), as a blind store does. Then one who was removed and made a fork at a node goes on hearing T's roster change there, and floods the node with its own role commits, for as long as the fork stands.
