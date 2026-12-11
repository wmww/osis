# verdicts-6 review
> Summary: tools/land's revert check and merge-branch's rewritten-history check contradict for a fix commit that intentionally restores a file.

A review fix removed an issues/untested-rules.md line the reviewed commit added (its test now exists). After a passing gate, `tools/land` refused it as a revert unless the message names the reverted hash; rewording the message rewrote history, which `merge-branch land` then refused ("gate it again"), costing a whole second gate. Prevention: let land's revert check skip notes/issues/spec paths, or let merge-branch accept a reword whose tree equals the gated one.
