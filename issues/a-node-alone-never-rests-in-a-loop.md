# A node by itself goes on replacing keys where things have roles on each other
> Summary: In 1 of 19,787 random runs of honest people whose things have roles on each other, one node by itself never comes to rest, against spec/actors.md §8 Rest. Its cause is not traced.
> Priority: normal
> Tags: perm

`honest_revokes_settle_loops` (osis-perm, `honest.rs`) with `RUNS=20000` says "a node by itself never comes to rest: 1". Its default of 3,000 runs does not meet it. It comes out the same with what a succession takes by its date (spec/actors.md §4.2) turned off, so that rule is not the cause.

"By itself" is 60 things done in a row with something still owed (`Net::alone`): either no end, or a long way to one.
