# A node's default side by where it holds admin
> Summary: vision/forks.md names "admin on one side but not the other" as information a node may use to pick a default side. Not built: today a node trusts only lowerings it made itself (spec/validity.md §5.2). Direction: at detection, a node holding admin on the thing on one side and not the other (directly or indirectly, through its node thing) takes that side; decided once, not re-judged later.
> Priority: normal
> Tags: engine, perm, keys-rethink

Open: a node whose node thing reaches the thing through several actors, admin on one side through one and on the other through another, gets no default from this rule. Check it against "No gain by a fork" and withholding (notes/forks.md, What follows from the rules) before building; bring problems to Tess.
