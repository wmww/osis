# An honest node's vouch can open a fork
> Summary: A node vouches for no revoke that opens a fork it can see (spec/validity.md §1.8). It cannot see one that rests on a commit it lacks, or on another's vouch: two shapes, each asking people anew.
> Priority: normal
> Tags: perm, engine

- **A fork somebody had closed opens again.** By his role on Org, Bob revokes Carol from Doc; she, unaware, revokes Org from Doc. Alice, on Carol's side, ends the fork by revoking Bob from Org. Her revoke comes with the role commits of Org (spec/commits.md §2 Held beside), not with those of Doc. Frank holds Doc and had Bob's revoke in time, not Carol's: his node vouches, and every node with no side is asked again. Test: osis-perm `repro_a_vouch_opens_no_fork_that_was_ended`.
- **Two vouches cross.** Bob revoked Carol and Erin, and Alice revokes him unaware. Carol's node had his revoke of Erin alone, and Erin's his revoke of Carol alone. Each vouches for what takes the other out. Test: osis-perm `repro_two_vouches_open_no_fork`.
