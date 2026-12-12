# A `keep_alive` value at the aspect's root never sheds its rewrites
> Summary: `keep_alive` rewrites by `overwrite` (`Op::Replace`); at the root that carries a reset, so no rewrite is ever superseded (spec/sync-compaction.md §2 Superseded parts) and every holder holds one commit per rewrite until each expires. At a map key it sheds. notes/ephemeral.md promises one per kept value.
> Priority: normal
> Tags: osis, engine

Test: `scale::overwrites_of_the_root_hold_their_last` (ignored on this issue; replay `cargo test -p osis-engine --test it -- --ignored --exact scale::overwrites_of_the_root_hold_their_last`): 5 and 20 root overwrites of a map aspect hold 5 and 20 commits at author and holder (100 hold 100). At a map key (a cursor map's own key) overwrites hold 2 at any count (`scale::overwrites_of_a_key_hold_their_last`).

Cause: `core/osis/src/keep.rs` `keep_alive` writes `overwrite(&v)`; at the root `osis_crdt::ops::replace` sets the fragment's reset, and `Fragment::supersedes` refuses a part with any reset.

Direction: a root rewrite that writes the value again with no reset (a register write writes even when equal, spec/crdt.md §5.6; a map or list value needs a write into its records instead), so the rewrite supersedes the one before.
