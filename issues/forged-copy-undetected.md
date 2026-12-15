# A writer's snapshot can carry a false copy of another's write
> Summary: Any writer may compact, and what its snapshot carries is its word. So it can show another author's write with a different value, which readers see under that author's name with no trace in the history.
> Priority: low
> Tags: security, crdt

By spec (spec/validity.md §2.6 Copies). A node holding both copies has proof, the author's signature against the forger's, but never compares them.
- **A forged value**: where both copies are held, byte order picks one, and the forger can choose a winning one (engine `retention::tests_forged`).
- **A false purge author**: naming itself lets the writer erase an admin's write at nodes holding only the snapshot (`retention::tests_carried::a_writers_misnamed_fact_lets_it_erase_an_admins_write_at_a_snapshot_only_node`).
- **A false removal** can move when another write died.

A writer can also invent a write nobody made. No option below detects that.

**Owed in any case**: the API should name an author only where that author's own commit is held, and nobody otherwise. Today `Osis::changed` names the author.

Options: leave it; a node holding both judges the snapshot invalid, or names its author; copies of different value never join, and the original wins. The last two make reads depend on whether the original is held.
