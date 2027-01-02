# An actor's keys where another actor has a role behind it
> Summary: What the rules of the design pass leave where one actor has a role on the thing behind another, found by core/test/actor-model: two sides of a fork share an actor, so who is out on one side reads on until the fork ends, which is a provisional call; and where the revoker is lost between two things with roles on each other, somebody still in has no key.
> Priority: normal
> Tags: keys, perm, security, tess-call

F is an actor behind which is X, H one behind which is Y, and H has a role on X.

## 1. Two sides, one actor (provisional, Tess has yet to see it)
Ann and Olga are admins of X and of Y, and put each other out of Y, neither having heard. So Y is forked, and each side has its own keys of H. X is not forked, and F has one set of keys, sealed to H. Were each side to replace F's keys because they are sealed to the other's end of H, that would go on for ever: two honest people, one fork.

**The rule in the model**: a seal to another side's end of H makes nothing due, as long as everybody whom that end is open to is in on some side of Y's fork. Each side seals F's keys to its own end too.
- **Why**: X gave a role to H, and who H is, is open until Y's fork ends. Nobody can settle that on X. The fork is shown, and indirect revocation is best effort (vision/permissions.md).
- **The price**: who is out of Y on one side alone reads X through H until the fork ends, those on the other side of it too.
- **What it does not open**: an end that somebody opens who is out of Y on every side, or a rival of H's keys made by who is in on no side. Each has a story with the rule's second half left out, where it does.
- **What it asks of an implementation**: who is in on some side of a thing's forks, for the actors that a key is sealed to (spec/validity.md §5.3 has a wider reading that is cheap; the model goes through the sides).

**The other choice**: H gets no key of F's while the fork lasts. Nobody reads who is out, and whoever is in X by H alone is shut out meanwhile, on both sides.

Stories: `two_sides_behind_one_actor_come_to_rest`, `a_rival_end_of_nobodys_side_opens_nothing`.

## 2. The revoker is lost between two things (a known limit)
F has read on Y. Ann puts Mallory out of X and replaces F's keys. H's keys were sealed to F's old ones, so Mallory opens them, and Ann may not seal the new ones to H until somebody of Y's has replaced its keys. Ann may not do that: F only reads Y. If she is lost then, whoever is in X through H alone has no key of F's, and nobody can give them one. It shuts somebody out and leaks nothing.

Story: `who_is_in_by_the_other_thing_alone_waits_for_the_revoker`, with the other way beside it: sealing to H at once leaves Mallory reading on.

The same where F has several ends and nobody left can replace one that is due.

**Direction**, not tried: Ann reads Y, or H's keys could not lead back to F's. So she can seal to those with a role on Y in place of H.

## Settled by a rule
**Nobody in holds the newest keys** (the second case of osis-perm's `honest_revokes_settle_loops`): as F, Ben puts Olga out of Y and replaces H's keys; Ann, not having heard, has F leave Y by a list that cannot name that. Olga is in, and the newest keys of H are Ben's alone. **Who made the keys of an end and hears that they are out seals them to those who are in**, who then replace them together with their own. It needs no role, as whoever opens a seed checks it against the key, and no judging of what comes later, as handing over to another end would: by then a node that is out holds nothing of Y to judge by.

Story: `crossed_revokes_leave_nobody_in_without_a_key`.
