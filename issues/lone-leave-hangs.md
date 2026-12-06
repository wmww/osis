# A lone node's `leave --leave-adminless` never returns
> Summary: osis-cli's `cli::sharing_commands_local_plan_cli_4` hangs (one thread at full CPU, killed after 11 minutes) at `leave G --leave-adminless` on a single in-memory node with no peers. Cause guessed: afea78c718 (a self-removal's drop waits for its leavers, `Opens::leavers_waited`), which waits where no peer exists.
> Priority: critical
> Tags: sync, tests

- Repro: `cargo test -p osis-cli --test it sharing_commands_local_plan_cli_4` on main after afea78c718 and 44f3f40a5e. The last call before the hang is `leave G --leave-adminless` (cli/tests/it/cli.rs:510); every earlier call returns.
- Cause not checked: no bisect run. The commit is the only recent change to self-removal.
- With no peer sharing the unit, no leaver exists, so the wait should end at once.
