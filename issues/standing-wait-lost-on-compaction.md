# A waiting standing for keys counts once its grant's boxes are compacted away
> Summary: a grant write whose `secrets.0` part a node dropped names nothing there, so a standing for keys waiting on a keyset that part's box names starts counting, and the node seals the holder at an older keyset.
> Priority: low
> Tags: security, keys, engine

spec/crypto.md §4 Key access, Standing for keys: "a part the node does not hold names nothing there" (engine `rotation::members::write_taken`). A `secrets.0` part is kept while a box it put is live, so this needs, all before the named keyset arrives: the node rotates A while the standing waits (the rotation leaves the holder out and removes the grant's box), then compacts past `ROLE_KEEP`. The keyset travels with the grant (Carried), so it stays missing that long only where it can never arrive (issues/role-commit-let-go-needed.md: a name arriving after the named was let go); then the older keyset may be one a removed party opens.

Direction: a dropped `secrets.0` part's record keeps the keysets each box to a holder named, as a dropped `keys.0` part's record keeps its keysets, and `write_taken` reads it. Test: the shape above, the named keyset withheld, a compaction past `ROLE_KEEP`, then the node's rotation must not box the holder.
