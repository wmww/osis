# A rotation through a grant across sides gives its rotator keys
> Summary: Where a grant gives its holder X the role and no keys (made on the other side), X's members may still rotate through the role; that side takes the epoch in, writes under it and adds the earlier epochs to its history, so the rotator reads everything. Fix: such an epoch waits. "No gain by a fight" stays, so this is built.
> Priority: normal
> Tags: engine, keys, security

notes/forks-principle.md (property 7; Roles and keys). Reproducer, disabled: engine `rotation::tests_forks::a_rotation_through_a_grant_across_sides_gives_no_keys` (`cargo test -p osis-engine --lib -- --ignored --exact rotation::tests_forks::a_rotation_through_a_grant_across_sides_gives_no_keys`). Bob (b's side) raises t to admin on y; at a's side t holds y's keys at read alone, yet a, t's member there, may rotate y's write role (`departures::may_rotate` counts every grant but keyless ones), and Carol takes a's write epoch in as her newest.

Cause: rotating needs only the role, never a secret (spec/keys.md §4), and the path clause covers grants alone. With no secret at all the rotator still wins: it rotates read, the honest holders it boxes take the epoch in and add the earlier epochs to its history (§13 History add).

## What the rule protects
Property 7, No gain by a fight: the party a side removed reads nothing of a thing by a grant that side made knowing the removal, until a holder on its own side writes the grant again. It matters at nodes reading by the removed party's side with no user's choice (a node that first held both lowerings together reads by the backdater's). With the rule off (ForkGrant `Seal="reseal"`): `NoGain` fails (`FG_reseal`), every other invariant passes (`FG_reseal_rest`). So the rule keeps one real property and nothing else; no write made on a side since the fight depends on it.

## The fix
An epoch is established only where each grant its rotation commit's stated path runs through is taken in for keys, as it stood when the commit applied; until then it waits like any epoch whose names are not held (superseding nothing, written under by nobody, given no history add). No node counts the role to rotate over a grant beyond what is taken in for keys of it. Model: `FG_rot` passes (`NoGain`, `RotLive`: a rotation through a side's own grant is taken in there), `FG_rot_take` fails `NoGain` without the wait.
- spec/keys.md §9 Established: one more condition, in §12 Taken in for keys's words for a path. §2 Who rotates: "may rotate" counts a grant at most at the role its tenure is taken in for keys at.
- Engine: the path half of `members::write_keyed` (each hop by `tenure_keys` just before the commit) read by the Established judgement for the commit standing as the rotation commit (a freezing grant and a compaction snapshot's copy included). `departures::may_rotate` reads `seal_caps`: `key_skip` drops a grant whole, and the reproducer's tenure is capped at read, not dropped.
- Check Withdraws (§13) does not count such an epoch as unsuperseded, or each hostile rotation costs that side one rotation.
- Tests: the reproducer, and one with the rotator holding no secret of the thing (no history add into its epoch).
- Cost: the one-side stall already stated (notes/forks-principle.md, Roles and keys). No new pending reason: the commit applies, its epoch waits.

## Why the rule stays
A removed party reading a thing granted after the fight is a bug (Tess). The rule cannot be traded for better defaults: held first can be gamed (a removed party gets its counter-removal, stamped after the honest removal and not listing it, to third nodes first; withholding stretches the window: notes/disputes.md), so honest nodes side with it unknowingly whatever a node with no order does, and making held-first nodes wait too would let any removed party pause the thing at every honest node for good. Model: `ForkUndecided` `U_reseal_gain` fails `NoGain` through such a node exactly as `FG_reseal` does. A grant waiting whole on the other side (role and keys together) is no way out: keys would feed the walk, and `FW_self_fix` has no fixpoint (`FW_two_strat` fails `Agree`).
