# Reference index
> Summary: The engine's rebuildable index of references in held data (`engine/refs.rs`, `refs/bodies.rs`): what counts, the two records it is made from, large values, and what is derived from it: backlinks, the closure walk, which blobs a state links.

**Principle**: a reference is counted for one of two reasons, a state that reads as holding it or a held body that counts, and each reason has one record that says what it gave. Everything else that asks what references what reads the rows those records wrote.

| record | holds | written |
|---|---|---|
| the rows (`TO`, `FROM`) | per side, source, aspect, target and kind: how often. By target and by source, always in one call | `note_rows` alone |
| large values (`LINKS`) | per source, aspect and link: how often each side holds it, and the references in it | `move_link` alone |
| counted bodies (`Bodies`) | per commit: which of its bodies count, as what, and what each holds | `bodies::act` alone |

**Two sides** (`Side`), counted alone, as one does not follow from the other:
- *Now*: current values, and the held valid fires of durable signals. Backlinks read it alone. Its strongs hold their targets, but for a fire's.
- *History*: held valid bodies, fires included, of a thing whose setting has `history_holds_targets`. Its strongs hold.

**A state** has no record of what it gave: it is the record. It counts every strong and weak a read of it shows, at any depth, core aspects included. Hidden and invalid writes hold nothing.
- A join notes the difference at what it can reach (notes/crdt.md, Values as read), in the transaction that changes the state. Of a state held in part, what is read joined with that is loaded first: a key's other records, and whether a key naming a reference reads at all (`pages::ensure_read_with`); a reset done a page at a time counts what several pages read together once (`pages::join_reset`).
- A state written whole is compared whole with its rows.
- A count that falls below zero is a fault, so the commit received is set aside: wrong rows can show as a commit missing from history, far from their cause.
- The compaction trigger takes what a join unlinked from the same difference.

**Bodies**: whether a body counts is a verdict over its commit, judged without reading the body, as an open judges every commit. So every counted body has a row, also one that references nothing. What a body gave is taken off by its row, never by reading it again: it may be gone, or held as its leftover. No writer path counts a fire.

**Large values** are read once per aspect and link, when their chunks are held. A missing chunk leaves a wait (`WAITS`). Two links to one content have a row each: one may be lost here where the other is whole. Open: issues/refs-large-value-depth-room.md.

**Which blobs are linked** (`engine/tree_refs.rs`): the roots of a state's trees are the large values its rows say it holds. Those of a body are read from its bytes: they include its pages and values no read shows, which are its own to keep, and every held body has them, counted here or not.

## History holds
Where a thing's setting has `history_holds_targets`, every strong in a held body of its durable aspects holds its target, as long as the body is held (spec/data-model.md §8). The rule is about held bodies, not the exact history promised: ending the hold at the history bound would make the closure depend on when a schedule fired. A purge, or turning the flag off, ends it at once.
