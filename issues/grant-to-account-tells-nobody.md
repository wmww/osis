# A grant to an account reaches it only once it already holds the thing
> Summary: A grant tells nobody anything (it belongs to the granted-on thing); an app needs a way for someone to sync what they were given, and `osis grant` says "no node connected" when the grantee merely does not hold the thing.
> Priority: low
> Tags: app, cli, osis

Seen by hand: Alice grants Bob's account write on T; Bob's app never shows T, until Bob holds T by its tid, which only another channel can carry.

Not core: a grant is on the granted-on thing and reaches only who syncs that thing (Tess). The product needs a way to sync something you were given access to: an app-level design, not one in permissions. No earlier design was found in notes, issues or spec.

Meanwhile, `osis grant` exits 6 with "no node that may hold it is connected" while Bob's node was connected: it should say that the grantee does not hold the thing yet.
