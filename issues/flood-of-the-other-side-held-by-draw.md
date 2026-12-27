# What a node holds of the other side's role commits follows the draw
> Summary: In a fork, a reader on b's side comes to hold all of a's later role commits or only the first, by the world's seed, and it stays so. Taking a's side brings the rest, so no read is wrong. Cause untraced.
> Priority: low
> Tags: sync, perm

Admins a and b of T remove each other apart; reader c holds b's removal first. a then makes 12 grants on T, which give nothing on b's side. Once all are connected and quiet, c holds 12 of them at about half the seeds and 1 at the rest, and three days later no more; so does b. At every seed tried c reads a's writes once it takes a's side.

Replay: `forks::switching_sides_fetches_what_the_new_side_makes_valid` with its `world_of` seeds 0 to 9, counting `holds_commit` of the grants before `choose`.

Open: which of the two spec/sync-judgement.md gives. Two honest nodes on one side holding different sets at quiet is what notes/convergence-design.md rules out. Which draw decides it is the first thing to find.
