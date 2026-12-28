# A value kept alive at an aspect's root never sheds its rewrites
> Summary: A value rewritten whole at an aspect's root, to outlive its expiry, is written with a reset (`overwrite`), and a part with a reset is never superseded, so every node keeps one commit per rewrite until each expires. Under a map key it works.
> Priority: normal
> Tags: osis, engine

Counted: 20 rewrites of the root hold 20 commits, at a map key 2. No test keeps this. Cause checked: `osis_crdt::ops::replace` sets the reset, `Fragment::supersedes` refuses a part with one. Fix: write the value again without a reset. A register can; a map or list needs a write into its records.
