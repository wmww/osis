# An undo may double a list at a key with two records
> Summary: Where one commit writes into one record of a key and takes another out, its undo writes back what the key read into the first and brings the other back beside it: a list's items read twice. One honest `set` makes such a commit.
> Priority: normal
> Tags: crdt, engine

**How**: two put at a key at once, so it has two records, and one of them ends sooner (spec/history.md §9). A lasting `set` of the key's map writes into the lasting record and takes the other out. The undo (`undo::undo_at`, a map's `edits` and `removed`) restores the first from what the key read before, the join of both, and makes the second again from what it held. Both hold the list's items, under fresh dots. The same where one commit wrote into an entry and put another beside it, and that is redone.

- Seen for a list under an enum's case. Registers, and maps and enums of registers, read right: 14 of 48 mixes tried were undone, all as before, and the others refused as their values end apart (spec/history.md §14 Undo expiry). Nothing was lost.
- Replay: `an_undo_at_a_key_one_of_whose_records_ends` (core/engine/tests/it/history/paged.rs); `tests_undo::a_value_of_another_shape_comes_back`, its redo for commits of two writes too; `what_is_undone_reads_as_before_large` from 60365 and 70796.
- So that property fails about once in 800 seeds.

**Why no mend at the place**: restoring each record from what it alone held ties their registers, as all an undo writes has one stamp, so an older value may win. One entry for both (the direction below) replaces a record somebody may have written into since. Which of those an undo may take is a question for the rule, not the code.

**Direction**: a key that an undo both writes into and brings an entry back for comes back as one entry, with what it read before. Or, before that: a key has one record (issues/one-dot-under-many-keys.md has the like for a dot).
