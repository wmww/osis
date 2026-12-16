# A pair join through the daemon test found no holder once, under load
> Summary: `cli::commands_run_through_the_daemon_plan_cli` failed once in a gate (load 36): `osis_account::pair` in `pair_through` returned `Network("link: no holder answered")`; untraced, not reproduced in 12 runs (4 alone, 8 at once under `tools/heavy`).
> Priority: normal
> Tags: tests, cli

Failing assertion: cli/tests/it/cli.rs:317 (`osis_account::pair(joiner, &offer, cfg).unwrap()`), `Network("link: no holder answered")` (core/osis/src/share.rs `no holder answered`), gate log of branch `api-trim` (the socket and `peer://` listeners in one `listen` call). The joiner dials the daemon's `peer://127.0.0.1` address with no LAN; the offer's link must be followed within its follow time. 14ff52ccac since fixed a join waiting out the redial pause after a failed dial, which may be this. Cause otherwise guessed: the follow time is wall-clock and the gate ran at load 36 (the binary took 90 s, the test alone about 20 s). To trace: rerun at high load with `OSIS_NODE_TRACE=all` on the joiner and see whether the dial or the link's answer is late.
