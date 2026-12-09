# A rotation through a grant across sides gives its rotator keys
> Summary: On the side that defeats it, a grant made on one side gives its holder X the role and no keys, yet X's members there may rotate through that role, hold the epoch they make as its rotator, and that side takes the epoch in and writes under it. Either rotations through such a grant wait, or the "role but no keys" rule goes.
> Priority: normal
> Tags: engine, keys, security

notes/forks-principle.md (Roles and keys; Build plan, The path clause). Reproducer, disabled: engine `rotation::tests_forks::a_rotation_through_a_grant_across_sides_gives_no_keys` (`cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_forks::a_rotation_through_a_grant_across_sides_gives_no_keys`). Bob (b's side) raises t to admin on y; at a's side t holds y's keys at read alone, yet a, t's member there, may rotate y's write role (`departures::may_rotate` counts every grant but keyless ones), and Carol takes a's write epoch in as her newest.

Cause: the path clause covers grants, not rotations. A rotator holds the secret it makes, so "its writer holds no keys by the grant" is false for a rotation; re-seals and boxes need secrets the writer holds, so they follow once rotations are closed.

Two directions:
- **Wait**: a rotation is taken in for keys only where the grants its stated path runs through are, read as the path clause reads them (`members::write_keyed`), and "may rotate" counts the role over those grants alone. Cost: a thing whose only rotators on a side reach it through a grant made on the other side is not rotated there until an admin of that side grants again (granting again rotates, and its history holds the shared epochs and that side's own). Model first: ForkGrant has no rotation through a grant across sides.
- **Drop the rule**: a grant across sides gives keys on both sides, that side sealing its own keyset of X. The models show no write made since the fight leaking without it (`FG_reseal` fails only `NoTake`, its `NoLeak` passing); what it stops is the party the granter's side removed getting the thing's shared history on the granter's act alone, which an admin of its own side can already give it. Dropping it also drops the path clause.
