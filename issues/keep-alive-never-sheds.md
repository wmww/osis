# A kept value at an aspect's root never sheds its rewrites
> Summary: `keep_alive` rewrites with a reset when it keeps a whole aspect, and a part with a reset is never superseded, so every holder keeps one commit per rewrite until each expires. Under a map key it works.
> Priority: normal
> Tags: osis, engine

Test: `scale::overwrites_of_the_root_hold_their_last`, ignored on this issue (20 rewrites hold 20 commits; at a map key always 2).

Cause checked: `osis_crdt::ops::replace` sets the reset, and `Fragment::supersedes` refuses a part with one. Fix: write the value again without a reset. A register can; a map or list needs a write into its records.
