# Honest flows raise warning notifications
> Summary: Ordinary flows with no fault and no hostile party still fire notifications: a single-use link race's loser by the sharer's finalization is told `stranded`, and a timed grant ending at `until` tells `own_write_invalid` of the node's dial entries and `not_held` beside `lost_access`. Allowed as Interim naming this issue. `diag` prints none of the kinds' data.
> Priority: normal
> Tags: engine, sync, cli, tests

**Race loser stranded** (osis-sync `links::race_flip`, Interim `expect_stranded(2)`): node 0 finalizes node 1's join and its frontier drops node 2's; node 2, whose own join gave it K by its view, is told `stranded` on K and the target (the target's names nobody in `by`: untraced) rather than losing access. Untraced whether it settles as lost access once it holds the finalization.

**Timed grant ending** (osis-account `a_node_acts_for_the_account_while_it_may_write`; osis `tracking::an_until_passing_tells_tracked_role_reads`): `lost_access` with `not_held` of the node's strong to the thing, and its dial entries on the account and profile told `own_write_invalid` though they were made while it held the role (retained copy: the records stay held). Waits on `forget-on-loss` (lost access forgetting the thing).

**`diag` drops the kind's data** (checked: `cli/src/cmd.rs` `diag_line`): it prints the message and `details`; `commit`, `things`, `thing`, `target` are printed neither as text nor in `--json`.

**The check**: every `ManualNet::run` and `advance` fails at a notification its test does not expect (`ManualNet::expect`); osis-sync's `World` checks at quiet (`notified_as_expected`).

