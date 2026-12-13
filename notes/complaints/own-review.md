# own-review
> Summary: A review brief named a commit already on main; the claimed branch and the gate did not say so.

The brief said to review a8c5fbe164 and land through the gate; the job was already on origin/main (concurrent branches carried it). `tools/claim own-writes` and `tools/merge-branch gate` ran without saying the branch held nothing main lacked, so a full gate (about 25 minutes) gated main's code. A note from `claim` or the gate when HEAD is an ancestor of origin/main would have sent me to `--base` (notes/gate.md, Running it) or to no gate.
