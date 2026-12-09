# A thing's class by its mint admin's row differs from its walk mid-transaction
> Summary: osis-engine `rotation::tests_members::a_destruction_that_falls_gives_access_through_it_back` fails the debug check in `sync::units::class_of` ("its class by its mint admin's row, and walked": Read against Stub) once the pend table examines woken role commits at the transaction's end, inside the flows' loop. Two derivations of one class disagree; cause not traced.
> Priority: normal
> Tags: engine, sync

## What fails
`core/engine/src/sync/units.rs:885` (`class_of`, debug builds): `plain_class` (the mint admin's `AdminHold` row, refreshed just before by `judge_class`, equal to a fresh `admin_hold`) gives Read; `walked_class` gives Stub. At the failure, for X (`XI0Vu...`, mint admin `_hNOt...`, not destroyed): the row `AdminHold { role: Read, read: true, sync: true }`, but `rotation::role_here(X)` is `None` and `epochs(X)` holds no read and no sync secret, though X's grant holders name the mint admin as Admin. Reached in `Engine::run`'s flows loop (`end_flows`, `sync::units::settle` right after `apply::take_due` applied commits the destruction falling woke).

## Cause (guessed)
`plain_admin`'s premise, that a thing with no grants or secrets of its own has its role and secrets from its mint admin's alone, does not hold in some state a destruction falling passes through: either the row derivation misses an input the walk reads (role_here's `grants_count`, or a destroyed holder's grant), or the walk reads state not yet rebuilt this transaction (keysets, timelines) that the row's inputs already show. Before the pend table, role commits woken in a transaction applied in the next `reexamine`, after the end's drops, so the closure never judged this state. Trace which of the two derivations is wrong, then fix it (one derivation of the class, notes/principles.md: two routes to one value are a carve-out).
