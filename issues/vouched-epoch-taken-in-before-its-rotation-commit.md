# An epoch named as earlier is taken in before its rotation commit arrives
> Summary: spec/keys.md §9 Taken in for writes takes an epoch in where one taken in lists it or its history box carries it; a reader (its history add) or a rotator can so name any epoch whose secret it holds, so a node not yet holding that epoch's rotation commit takes in writes under it, another side's included, until the commit arrives; and refusing an epoch whose keyset is held invalid lets an invalid body block an honest covered epoch.
> Priority: normal
> Tags: keys, security, tess-call

Cause checked (model `ForkIntake` `FI_hadd`): H, a reader valid on both sides of a fork, holds the other side's epoch eo (a party on both sides is boxed by both) and adds to the history box of an epoch e taken in here an entry carrying eo's secret (valid: an add needs only the role its key names, spec/keys.md §4). A node holding e's rotation commit and the add, and not yet eo's rotation commit, takes eo in, so the other side's writes under eo count here until eo's rotation commit arrives and eo waits (its names). A rotator listing eo does the same. Where eo's rotation commits are held and all invalid (another side's rotator, a removed one), eo waits and nothing names it in (`FI_hadd_inv`; engine `rotation::tests_forks::a_reader_naming_the_other_sides_epoch_in_a_history_box_takes_nothing_in`).

That refusal has a cost: a keyset is held invalid wherever every body of it held is invalid, so anyone handing a node an invalid `keys.0` body writing the record of an honest superseded epoch whose rotation commit is covered and gone (spec/history.md §4) makes writes under that epoch wait there for good. The body is invalid, so peers drop it and only its author serves it, which bounds it to nodes it reaches directly; the history add it replaces as an attack is valid and served everywhere.

The lists and history boxes take in epochs whose rotation commits a node lawfully lacks (superseded and covered, spec/history.md §4), so the rule cannot ask for the commit. What would tell the two apart:
- count a history entry only from a writer that may rotate the role (as a list): a reader then vouches for nothing, and the refusal above could go; rotators still can (an entry's author is not plumbed to `keys::open_histories` today);
- take in an epoch named as earlier only where its rotation commit is covered (a held valid snapshot pair absorbs it), so one that may yet arrive is waited for;
- accept the window: it closes once the commit arrives (a store serves every side's), and a node takes nothing in for good (`TakenHeld` holds).

## Recommended decision (coordinator to confirm)
Not Tess's: the second option is a fix, not a limit. Take in an epoch named as earlier only where its rotation commit is covered (a held valid snapshot pair absorbs it), else wait for the commit; this closes both the reader's and the rotator's route, and the invalid-keyset refusal can go. Model it in `ForkIntake` first. Remove `tess-call`.
