# Honest flows raise warning notifications
> Summary: Ordinary flows with no fault and no hostile party fire warning notifications: the sharer of a single-use contact link gets `own_write_invalid` once it is redeemed; a newly paired node and a shared node get `not_held` at start. More found by the honest-run check (`ManualNet::expect`), allowed as Interim naming this issue. `diag` prints neither kind's details, so a user cannot tell what they are about.
> Priority: normal
> Tags: engine, cli, tests

**`own_write_invalid` on a contact link's sharer** (reproduced at bf9d534d3 by CLI and in osis-account with `ManualNet`): Alice `Realm::contact_link`, Bob `add_contact` it, `net.run()`; Alice's node thing fires `OwnWriteInvalid { commit, things: {A, X} }`, A her account and X a thing she holds no grant on (guessed: the link's seed thing, destroyed by the single-use redemption's finalization, taking with it a part of the commit that minted it). Probe: append to `a_contact_link_lets_both_grant_each_other` a read of Alice's `NOTIFICATION` fires (`core/osis/tests/it/common/mod.rs` `notified`). If the guess holds, the fall is the link working as designed, and telling the user "a change made on this device no longer counts ... make it again" is wrong.

**`not_held` at start** (CLI, cause untraced): the new node of `pair join` reports `not_held` at its first `serve`; the shared node of notes/dogfood.md reports it twice after redeeming a chat's and its link's locators.

**`diag` drops the kind's data** (checked: `cli/src/cmd.rs` `diag_line`): it prints the message and `details`, which are empty for both kinds; `commit`, `things`, `thing`, `target` are printed neither as text nor in `--json`.

**Also seen** (by the honest-run check, below): the redeemer of a contact link fires `stranded` (`LeftOut` by the sharer) on a thing of the link (osis-account `a_contact_link_lets_both_grant_each_other`); a paired node fires `not_held` of the account (every osis-app `sync::` test). A role ending at its `until` fires `lost_access` and `not_held` (osis `tracking::an_until_passing_tells_tracked_role_reads`), and the node's dial entries on the account fall as `own_write_invalid` (osis-account `a_node_acts_for_the_account_while_it_may_write`): a write the user never made.

**The check**: every `ManualNet::run` and `advance` fails at a notification its test does not expect (`ManualNet::expect`). The kinds above are allowed as Interim naming this issue (osis-account `pairing_not_held`, `contact_link_falls`; osis-chat's relay test; osis-app `sync::two_clocked`); `a_contact_link_and_a_pairing_notify_nothing` (osis-account, ignored on this issue) fails until they are fixed. `diag` still drops the kinds' data.
