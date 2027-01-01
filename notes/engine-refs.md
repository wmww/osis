# Reference index
> Summary: The engine's rebuildable index of references in held data (`engine/refs.rs`, `refs/kept.rs`): what counts, large values, and references in accessible history. It serves backlinks and the closure walk.

**Principle**: a row says exactly what the held state of an aspect references now. It changes in the transaction that changes the state.

- Two tables: by target, so a backlink listing and "does this source hold a strong to it" are range reads; and by source, with counts.
- **Counted**: every strong and weak a read of the value shows, at any depth, core aspects included. Hidden and invalid writes hold nothing. A durable signal's rows are what its held fires name. Ephemeral fires are not indexed.
- **Large values** are read once per aspect and tree, when their chunks are held, and their references kept in a row. A missing chunk leaves a wait. Two trees of one content have a row each: one may be lost here where the other is whole. Open: issues/refs-large-value-depth-room.md.
- **Upkeep**: a join notes the difference at what it can reach (notes/crdt.md, Values as read). Of a state held in part, what is read joined with that is loaded first: a key's other records, and whether a key naming a reference reads at all (`pages::ensure_read_with`); a reset done a page at a time counts what several pages read together once (`pages::join_reset`). A whole write compares the whole state with the rows.
- Reference events are queued only once `Engine::watch_references` turned them on.

## History holds
Where a thing's setting has `history_holds_targets`, every strong in a held body of its kept aspects holds its target, as long as the body is held (`refs/kept.rs`; spec/data-model.md §8). The rule is about held bodies, not the exact history promised: ending the hold at the history bound would make the closure depend on when a schedule fired. A purge, or turning the flag off, ends it at once.
