# A grant to an account reaches it only once it already holds the thing
> Summary: `grant T ACCOUNT ROLE` writes the grant and waits out its time; the grantee's nodes are never told, so nothing reaches them until they hold T by its tid, which only another channel can carry. The app has no way to take it either, and the CLI says no node was connected while one was.
> Priority: normal
> Tags: osis, cli, app

Seen by hand, Alice and Bob contacts, both daemons up on one LAN: `osis grant T BOB write` exited 6 with "done here; no node that may hold it is connected", though Bob's node was connected. Bob's app never showed T. Only after `osis -s bob op me holds.0 '' add strong(T)` did T arrive and show. In the team case the same: Bob, granted write on a team that has write on D, read D only after `hold D`.

Cause: by design so far (notes/cli.md: "a grant to a holder whose nodes do not yet hold the thing runs to the timeout"). Nothing tells a grantee what it was given; a link carries the tid itself, a grant does not.

Direction (needs Tess): something the grantee reads that names what it was granted, for example an entry the granter writes on the grantee's profile or a notification on its node, which an app shows as "shared with you". Meanwhile the CLI message should say that the grantee does not hold the thing yet, not that nobody is connected.
