# Honest flows raise warning notifications
> Summary: Ordinary flows with no fault and no hostile party fire warning notifications: the sharer of a single-use contact link gets `own_write_invalid` once it is redeemed; a newly paired node and a shared node get `not_held` at start. `diag` prints neither kind's details, so a user cannot tell what they are about. No test checks that an honest run fires no warnings.
> Priority: normal
> Tags: engine, cli, tests

**`own_write_invalid` on a contact link's sharer** (reproduced at bf9d534d3 by CLI and in osis-account with `ManualNet`): Alice `Realm::contact_link`, Bob `add_contact` it, `net.run()`; Alice's node thing fires `OwnWriteInvalid { commit, things: {A, X} }`, A her account and X a thing she holds no grant on (guessed: the link's seed thing, destroyed by the single-use redemption's finalization, taking with it a part of the commit that minted it). Probe: append to `a_contact_link_lets_both_grant_each_other` a read of Alice's `NOTIFICATION` fires (`core/osis/tests/it/common/mod.rs` `notified`). If the guess holds, the fall is the link working as designed, and telling the user "a change made on this device no longer counts ... make it again" is wrong.

**`not_held` at start** (CLI, cause untraced): the new node of `pair join` reports `not_held` at its first `serve`; the shared node of notes/dogfood.md reports it twice after redeeming a chat's and its link's locators.

**`diag` drops the kind's data** (checked: `cli/src/cmd.rs` `diag_line`): it prints the message and `details`, which are empty for both kinds; `commit`, `things`, `thing`, `target` are printed neither as text nor in `--json`.

**Why no test caught it**: notification tests provoke each kind on purpose and check it fires; flow tests (contacts, links, pairing, chat relay) check the end state only. Nothing asserts the converse: an honest run fires no warning-class notification it did not cause. The same blind spot hides every spurious `lost_access`, `parked`, `mismatch`, `refused` or `stranded` from a flow that ends right, and every misreported fall the end state does not show. Direction: an end check in the world harness and in the osis/account/chat flow tests (honest scripts: the warning notifications fired are exactly those the script expects), plus diag printing each kind's fields.
