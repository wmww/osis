# Erased content stays readable in earlier versions of a state
> Summary: Two ways a purged or removed value's bytes stay in the store file: a shredded rewrite whose bytes are unchanged is skipped, and a state moving from its own row into pages leaves the old row unshredded.
> Priority: critical
> Tags: security, store, engine, retention

Breaks prompt, permanent deletion (vision/abstract-model.md, Purge): whoever reads the device's disk can recover the content.

1. osis-store `cat_put_to` returns early when a row's bytes are unchanged, also for a shredded write. A covered drop erases earlier versions by writing the same state again, shredded, so nothing is shredded. Smallest case, run on branch `ballast-simple-keys`: keep a day of history, add a member to a set, remove it, purge it; the writer's own store still holds it.
2. Engine `write_state` does not shred a state's own row when the state moves into pages. A later purge rewrites only the pages.

On main: a history showing each fails there and passes with its fix (the set case itself was not run on main).

**Fixed on the branch** (core/store/src/store.rs, core/engine/src/engine/tx.rs, a few lines), with a history test of it (engine `history::erased`). If the branch does not land, bring both over.
