# `watch --timeout` races the initial values
> Summary: `osis watch --timeout` starts its deadline when the subscription is made, before the initial values arrive, so under load a short timeout ends having printed none; cli::watch_initial_not_counted_plan_cli_4 fails so at times in a full gate.
> Priority: normal
> Tags: cli, tests

`stream` (cli/src/cmd.rs) takes its deadline after `subscribe` returns, while the initial values come later through the subscription's callback. With `--timeout 50ms` and a loaded machine, the whole-thing `--json watch` in `watch_initial_not_counted_plan_cli_4` timed out with 0 of its 2 initial lines (exit 6). It passed alone and 48 times side by side; the failure was seen once, in a full gate.

The test asserts on a wall-time race, which default tests must not. Either the timeout counts from the initial values (notes/cli.md, Streaming: initial lines are printed, not counted), or the test stops depending on 50 ms being enough.
