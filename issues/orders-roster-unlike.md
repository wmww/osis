# Two readers read t's roster unlike in forks::orders_read_alike, after the sides fix
> Summary: `forks::orders_read_alike_large` seed 129050663671 fails on main at faacde8402 (after fa30b9b1ee fixed the earlier seeds): readers 3 and 4 hold different rosters of t. Cause untraced.
> Priority: normal
> Tags: engine, tests

Found by the own-writes review gate. Fails the same with a8c5fbe164 (own writes) reverted from faacde8402, so not caused by it.

- Replay: `OSIS_ORDERS_START=129050663671 OSIS_ORDERS_SEEDS=1 cargo test -p osis-engine --test it -- --ignored --exact forks::orders_read_alike_large`
- Fails at core/engine/tests/it/forks.rs:525 `readers 3 and 4 read t's roster unlike`: both hold the same admin and readers but one; one holds `puvkT8jggrUZrqzKvnSn` as a reader, the other does not.
- Seeds 206196956392 and 206196956407 (the untested-4 gate) were filed on the earlier issue; check whether fa30b9b1ee fixed them.
