# Two readers read P's roster unlike in forks::orders_read_alike
> Summary: `forks::orders_read_alike_large` seed 104452420663 fails on main at 5d281119a3: readers 3 and 4 end holding different admins on P's roster. Cause untraced.
> Priority: normal
> Tags: engine, tests

Found by the header-thing gate; the seed fails the same on its base 5d281119a3 (`tools/bin-at`), so the header clause change did not cause it.

- Replay: `OSIS_ORDERS_START=104452420663 OSIS_ORDERS_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact forks::orders_read_alike_large`
- Seed 362206221082 (the untested-3 gate) fails the same at e8a8dee4e1: `readers 3 and 4 read t's roster unlike`.
- Seeds 206196956392 and 206196956407 (the untested-4 gate, at 64cee98a71 plus a test and redundant snapshot clauses) fail `forks::orders_read_alike_large` too (message not kept).
- Fails at core/engine/tests/it/forks.rs:525: `readers 3 and 4 read P's roster unlike`: both hold the same three readers; one holds admin `n7Cx1fVAvhmJmKMOuerg`, the other `RR8iWY4vCfTiSJYLB6ns`.
- Cause untraced. A guess to check first: 52ee1f81c9 (an admin its reading has lowered writes its counter-removal, judged trusting it), the newest change to how lowerings are written.
