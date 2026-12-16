# A kept value at an aspect's root never sheds its rewrites
> Summary: `keep_alive` rewrites with a reset when it keeps a whole aspect, and a part with a reset is never superseded, so every holder keeps one commit per rewrite until each expires. Under a map key it works.
> Priority: normal
> Tags: osis, engine

Counted: 20 rewrites of the root hold 20 commits, where at a map key they hold 2. No test keeps this.

Cause checked: `osis_crdt::ops::replace` sets the reset, and `Fragment::supersedes` refuses a part with one. Fix: write the value again without a reset. A register can; a map or list needs a write into its records.
