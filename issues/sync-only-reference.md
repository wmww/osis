# A reference from a thing that holds only sync on its target
> Summary: Tess wants a strong reference from G to T, where G holds only sync on T, to bring T, kept in a blind store, to whoever syncs G. A reader of G gets it (its role on T through G is sync); a node keeping G in a blind store does not: its walk stops at G and G's kept unit's scope is G's readable closure, which T is outside. To design.
> Priority: low
> Tags: sync, spec

## Wanted
G holds sync on T (no read), G -> T strongly. Whoever syncs G should hold T kept in a blind store: a reader of G, and a node keeping G in a blind store.

## What the spec gives (spec/sync-set.md §2)
- A reader of G meeting the strong judges T by its own role there, sync through G: it keeps T's kept unit in a blind store once it holds a sync secret of T (boxed to G).
- A node keeping G in a blind store reads none of G's strongs and stops at G: it never holds T. G's kept unit carries G's readable closure, and G's keys open T only at read or above.
- The node closure asks only that a reference from something that cannot read its target does not keep the target (spec/sync-set.md §2 Node closure); it promises nothing here, so this is a wish beyond the requirement.

## In the way
Carrying T under G's kept unit would make it hold what G cannot read and put a stamp of G's writers on T's blobs (they cannot write T). It needs a design step: G's own data telling a node keeping G in a blind store which kept units to keep beside it, judged by G's readers from the grants it carries.
