# Readers of two sides of a fork share nothing, so neither gets the other's later role commits
> Summary: Where a reader stands on one side of a fork, the admin revoked on it has no role there, so the two share nothing of the thing. The reader gets that admin's later role commits only when it takes that side, and so can take it in full only with somebody of it connected.
> Priority: normal
> Tags: sync, spec, tess-call

Admins a and b of T revoke each other apart; reader c holds b's revoke first. a then makes 12 grants on T. Connected and quiet, b and c hold 1 of them (`forks::switching_sides_fetches_what_the_new_side_makes_valid`). Taking a's side, c gets all.

Checked against the text: a reader judges a peer's role by its own reading (spec/sync-opens.md §3) and names T only to a peer with a role there (§4); a refused one shows, once a connection, what gives it its role (§6). A blind store of T serves both sides, and each hears all through it.

**For Tess**: leave it, or have a reader share T's role entries with whoever may have a role on some side (spec/validity.md §5.3)? Then one who was revoked and made a fork at a node goes on hearing T's grants change there, and floods the node with its own role commits, for as long as the fork stands.
