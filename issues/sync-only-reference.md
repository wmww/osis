# A reference from a thing that holds only sync on its target
> Summary: Tess wants a strong reference from G to T, where G holds only sync on T, to bring T in a blind store to whoever syncs G. A reader of G gets it. A node keeping G in a blind store does not.
> Priority: low
> Tags: sync, spec, keys-rethink

That node reads none of G's references, and what it keeps for G is what G can read, which T is not (spec/sync-set.md §2). Putting T's data into G's unit would make it hold what G cannot read, stamped by writers who cannot write T.

So it needs a design: G's own data telling such a node which other units to keep, judged by G's readers from the grants it carries.
