# A world call waits on nothing after a fork and losses
> Summary: World seed 948405899507 (`promises_hold_of_any_history_plain`, 100 steps, a fork among them) fails on main: `World::quiet`'s catch-up wait never ends (`net.rs:615`, `a call waits on nothing due within an hour`). Untraced. Seeds 738743883591 and 953788512289 failed alike until a blind store took again the role parts a loss forgot; this one does not move with that fix.
> Priority: normal
> Tags: sync, tests

**Replay**: `OSIS_WORLD_START=948405899507 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`.

**Seen** (`OSIS_NODE_TRACE=all`, `record blobs` lines): on thing `w5TT..`'s thing unit several nodes end with record blobs shown and not held, as in the traced seeds; which node waits and why is not yet known. First check whether two nodes judge a record's certificate epoch differently (issues/certificate-epoch-node-local.md) and why.
