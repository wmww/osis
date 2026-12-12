# A root `keep_alive` value never sheds its rewrites
> Summary: `keep_alive` rewrites by `overwrite` (`Op::Replace`), which carries a reset, so no rewrite is ever superseded (spec/sync-compaction.md §2 Superseded parts): every holder holds one commit per rewrite until each expires. notes/ephemeral.md promised one per kept value.
> Priority: normal
> Tags: osis, engine

Cause guessed from the code, no test: `core/osis/src/keep.rs` `keep_alive` writes `overwrite(&v)`, `Op::Replace`; at the root `osis_crdt::ops::replace` sets the fragment's reset, and `Fragment::supersedes` refuses a part with any reset. At a map key path, `Replace` is a reset and puts (a fresh entry), refused alike, and a fresh entry is a record, which no rule supersedes.

Direction: a rewrite that writes an equal value and sheds: at a register a write with no reset (`Op::Put` at a register position writes even when equal, spec/crdt.md §5.6), at a key a write into the live entry. Test: held commits after n and 10n rewrites at a holder, as `scale::edited_ephemeral_elements_hold_their_last_edit`.
