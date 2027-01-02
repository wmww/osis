# An actor's keys where another actor has a role behind it
> Summary: Three cases that the rules of the design pass do not settle, found by core/test/actor-model. Two sides of a fork share one actor and replace its keys in turn, for ever. Crossed revokes leave somebody still in without keys. So does losing the revoker, where two things have roles on each other.
> Priority: critical
> Tags: keys, perm, security

F is an actor behind which is X, H one behind which is Y.

## 1. Two sides, one actor: it never comes to rest
H has a role on X. Ann and Olga are admins of X and of Y, and put each other out of Y, neither having heard. So Y is forked, and each side has its own keys of H. X is not forked, and F has one set of keys. F's key for a role of H's has to be sealed to H:
- Ann's node seals it to her side's end of H. To Olga's node that is an end made by, and open to, somebody who is out. So F's key is due, and it replaces it, sealed to its own end of H. To Ann's node that is due in turn.
- Two honest people, one fork. It needs no roles of the things on each other.

Story: `two_sides_behind_one_actor_replace_each_others_keys_for_ever`.

**At fault**: "each side replaces ends by its own reading" supposes that each side has ends of its own. Where the fork is one thing further in, the sides share the actor. Rest, and no key open to who is out by one's own reading, cannot both hold there, unless H gets no key of F's while the fork lasts.

**Choices**: (a) a seal to an end of the other side's makes nothing due while that fork lasts: it rests, and who is out of Y on one side reads X through H until the fork ends; (b) H gets none while it lasts: no leak, and whoever is in X by H alone is shut out. (a) is what "an end is another side's" says one thing further out.

## 2. Nobody in holds the newest keys
F and Olga are admins of Y. As F, Ben puts Olga out of Y and replaces H's keys: a succession `S` that only F's people open. Ann, behind F too and not having heard, has F leave Y. Her list cannot name Ben's revoke, so this falls: Olga is in, F is out.
- Olga goes on from the last keys made by somebody in, which makes a rival of `S`. She cannot name `S`, as she does not hold its keys.
- Whoever is outside of Y and had `S` first stays with it. On X, where H has a role, Ann and Ben do, and seal F's keys to `S`. Olga, in X through H, opens none of these.
- It is shown, as a fork of H's keys, for good. Each outsider's user can end it for that node. Honest people alone made it.

Story: `crossed_revokes_leave_one_still_in_without_a_key`. It is the second case of osis-perm's `honest_revokes_settle_loops` (seed 3), so handing over (spec/actors.md §8) did not close it either.

**At fault**: who made an end and is out may be the only one to hold it, and nothing has them pass it on. **Direction**, not tried: they hand over to the end of those still in; they know that they are out.

## 3. The revoker is lost between two things
F has read on Y, and H a role on X. Ann puts Mallory out of X and replaces F's keys. H's keys were sealed to F's old ones, so Mallory opens them, and Ann may not seal the new ones to H until somebody of Y's has replaced its keys. Ann may not: F only reads Y. If she is lost then, whoever is in X through H alone has no key of F's, and nobody can give them one.

Story: `who_is_in_by_the_other_thing_alone_waits_for_the_revoker`, with the other way beside it: sealing to H at once leaves Mallory reading on.

**At fault**: a revoke here does need somebody else online. **Direction**, not tried: Ann reads Y, or H's keys could not lead back to F's. So she can seal to those with a role on Y in place of H.
