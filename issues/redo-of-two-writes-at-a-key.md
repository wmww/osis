# A redo may double a list that one commit wrote twice at a key
> Summary: Where one commit wrote into an entry and put another under the same key, undoing it reads as before, but redoing it gives what both held to one of them and what one held to the other: a list's items read more than once.
> Priority: low
> Tags: crdt

The undo writes into the entry that was there and takes the put one out. Its own undo (`undo::undo_at`, a map's `edits` and `removed`) restores the first from what the key read before, which is the join of both, and the second from what it held. Sets and maps read the same all the same, and a register reads the later dot's. Replay: `tests_undo::a_value_of_another_shape_comes_back`, its redo for commits of two writes too.

Direction: a key that an undo both writes into and brings an entry back for comes back as one entry, with what it read before.
