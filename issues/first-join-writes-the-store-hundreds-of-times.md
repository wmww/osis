# Joining makes a node sync its disk over a thousand times
> Summary: A new account redeeming one contact link commits its stores some 400 times, about 1400 disk syncs, so joining takes 10 to 20 s on an ordinary disk while the processor idles. Pairing grows the same way with what the account holds.
> Priority: normal
> Tags: sync, engine, performance

Counted by hand with `strace -f -c -e trace=fsync,fdatasync` on `osis --no-lan --dial ADDR contact add LINK`, a fresh store against a fresh sharer on one machine: 1271 to 2486 disk syncs, more with each contact link the sharer had made before. One run took 18 s for 1.9 s of processor time. One sync took 5 to 7 ms. With stacks (`strace -k`): 1498 by redb, 784 by the root slot (two each time it is written), so about 390 commits that shred. Pairing a node into an account of 10 things took 5 s, of 70 things 40 to 65 s (the machine loaded).

Untraced: which transactions these are. The trace (`OSIS_NODE_TRACE=all`) shows 66 driver steps, the longest 2 to 4 s each, so a step commits many times.

Direction: count store commits per driver step in a test (`growth.rs` counts work so), then have a step's deliveries and their verdicts land in few transactions. Shreds of one step can share one write of the root.
