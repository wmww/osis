# A piece cut from a state does not say what was left out
> Summary: Most losses of values kept in pages came of a piece of a state read as if it were whole. A state loaded in part now says so. A piece cut from one does not, and who may ask it what is kept right by comments.
> Priority: normal
> Tags: crdt, engine, tests

- **What does not say it**: `Fragment::reach`, `part_at`, `positions_at`, `Seq::footprint` and `each_piece` give a plain `Fragment`, which answers "absent" for what was left out. They are cut for a join alone, and `tests_model::reach_holds_the_change` holds them to it. `recs::of_loaded` and `loaded` go around the mark that a loaded state has (`recs::Part`).
- **A piece cannot be judged alone** even where it says what it lacks: whether what lies in it shows hangs on the path above it, and on the other records of its key or dot (issues/what-a-map-entry-is.md).
- **`Fragment::remove_gone_at`** tells from the writes at a position what it was before, which is not enough where another shape stood above it or elements moved. It is a shortcut for a join of all bodies, with exceptions; only a rebuild is exact.

Direction: a type of its own for a piece, which can be joined and asked nothing else.
