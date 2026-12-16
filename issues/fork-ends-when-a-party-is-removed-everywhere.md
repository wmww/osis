# A fork ends when a party is removed on every side
> Summary: vision/forks.md says a fork ends at every node once one of its parties is removed on every side. Not built: each node's user has to choose. A model found two gaps the rule must close.
> Priority: normal
> Tags: engine, perm, tess-call, keys-rethink

## Question for Tess
vision/forks.md lets an admin on every side end a fork by removing a party. Found since: that end may not last. Admins are equal, so the loser can backdate a removal of that admin, and the fork opens again. Only a party removing itself ends it for good. Is a fork that can reopen fine, or should only a party's own leave end it everywhere?

Either way, with both parties removed, neither lowering applies.

## The rule
Once a party is removed on every side, its lowering is defeated everywhere, choices on that fork drop, and pending nodes go on. The ender is an admin standing on every side, or a party of the fork. No change to wire or API. Cost: the losing side's writes since the fork are excluded at every node.

Models: core/test/tla/forks/README.md (When a fork ends). Test: osis `promises::a_fork_ends_once_a_party_is_removed_on_every_side`, ignored on this issue.
- It is well defined whatever order things arrive in, as ending a fork only takes sides away. Nested forks end together.
- **Two winners**: C removes A and B, or one leaves and C removes the other.
- **Not final**: the loser backdates a removal of C that puts C's act on one side only. It lasts only where the ender's role does not rest on the loser.
- Nobody gains by it: a party granted on the losing side reads nothing more. The full set of checks with both sides granting was not finished.
