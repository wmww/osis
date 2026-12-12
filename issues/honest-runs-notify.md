# Honest flows raise warning notifications
> Summary: Ordinary flows with no fault and no hostile party still fire notifications: a contact link's redeemer is told `stranded` on the link's thing (left out by the sharer's finalizing rotation), and a timed grant ending at `until` tells `own_write_invalid` of the node's dial entries and `not_held` beside `lost_access`. Allowed as Interim naming this issue. `diag` prints none of the kinds' data.
> Priority: normal
> Tags: engine, sync, cli, tests

**Redeemer stranded** (osis-account `a_contact_link_lets_both_grant_each_other`, Interim `contact_link_strands`; osis-sync `links::` Interims; the CLI's `contact add` fails `Stranded` while it lasts, so the dogfood recipe cannot add the shared node's contact): the single-use link's finalization rotates K and boxes nothing to the joiner's account (`LeftOut` by the sharer), so the joiner is stranded until the sharer re-seals it from its Stranded report; it then strands and unstrands again (a second notice of the same epoch: a unit not heard out drops its stranding, `status::judge_strandings`). Cause of the left-out untraced (guessed: the sharer lacks the joiner's keyset, or the join is not taken in for keys, when it finalizes; spec/keys.md §12 Seal).

**Timed grant ending** (osis-account `a_node_acts_for_the_account_while_it_may_write`; osis `tracking::an_until_passing_tells_tracked_role_reads`): `lost_access` with `not_held` of the node's strong to the thing, and its dial entries on the account and profile told `own_write_invalid` though they were made while it held the role (retained copy: the records stay held). Waits on `forget-on-loss` (lost access forgetting the thing).

**`diag` drops the kind's data** (checked: `cli/src/cmd.rs` `diag_line`): it prints the message and `details`; `commit`, `things`, `thing`, `target` are printed neither as text nor in `--json`.

**The check**: every `ManualNet::run` and `advance` fails at a notification its test does not expect (`ManualNet::expect`); osis-sync's `World` checks at quiet (`notified_as_expected`).
