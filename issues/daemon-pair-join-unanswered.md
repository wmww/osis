# A pair join through the daemon got no answer once, under load
> Summary: cli `commands_run_through_the_daemon_plan_cli` failed once in a gate at load 36: `osis_account::pair` returned `Network("link: no holder answered")`. Untraced, not reproduced in 12 runs.
> Priority: low
> Tags: tests, cli

The joiner dials the daemon's `peer://127.0.0.1` address with no LAN. Guesses: a join waiting out the redial pause after a failed dial (fixed since, 14ff52ccac), or the follow time, which is wall-clock. If it comes back: `OSIS_NODE_TRACE=all` on the joiner says whether the dial or the link's answer is late.
