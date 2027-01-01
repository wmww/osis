# Undo leaves the first value of a struct's plain field
> Summary: Where a struct stood without a field and a commit wrote that field a plain value (text by register, number, reference), undoing the commit leaves the value: nothing takes one field's write out.
> Priority: normal
> Tags: crdt

Spec/history.md §14 wants the aspect to read as before. A composite written into a missing field is taken out by a reset there, but a register below the aspect's root carries none (spec/crdt.md §3.3 Registers), so `undo::undo_at` writes nothing for it, and the revert answers that there was nothing to undo. Replay: `tests_undo.rs`, `undo_and_redo_restore_the_read` without its `without_first_fields`, which takes such fields out of what it compares.

Direction (a change of the spec, no mend of the undo): let a nested register carry a reset, as the root's does. What that costs: every rule that says it cannot (the grammar, `embed`, the winners' kinds, the model), and bytes only where an undo writes one.
