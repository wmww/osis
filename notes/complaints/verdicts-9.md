# verdicts-9
> Summary: A gate waited 26 minutes for the heavy lock held by another task's TLA run past its limit.

- The gate's hold waited 1543 s on `core/test/tla/run.sh opensverdict OVB_forget_holder` (opens-followup), which heavy itself reported "past its limit". A run past its limit that heavy could stop, or a TLA run under `--short`-style caps, would have saved it.
- `tools/merge-branch land --fixed` refused a reworded commit with the failure's disable commit on top (the tree differs from the gated one), so the disable needed a gate of its own; meanwhile another task disabled the same property on its own issue. The rule (disable, then land with `--fixed`) and the tool disagree when the land also needs a reword.
