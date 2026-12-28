# In an open fork a store still serves some who have a role on no side
> Summary: What may be on some side (spec/validity.md §5.3) is wider than the sides. So a blind store serves a revoked party, and takes its stamps where it could write, while the fork stands. A revoked admin can start a fork at will.
> Priority: critical
> Tags: perm, sync, security, spec, tess-call

Against spec/sync-store.md (Properties, A revoked writer stops).

**Smallest known case** (roles-model `what_takes_two_steps_is_read_as_may`, which asserts today's wrong outcome): Alice and Eve revoke each other from A. On her side Eve revokes Frank. On hers Alice lets Dave in, and Frank, who still has his role there, revokes him. No side gives Dave a role. The open reading gives him one, as "Dave is in only where Frank's revoke falls, and there Alice's grant falls too" takes more than one step to see. A role put together from sides that differ in two contested grants is given as well (notes/forks.md, Blind stores).

**What Dave gets**, by reading: the grants and ciphertext made since, but no key, by the revoke's rotation (argued, not tested in this case). Having had write, he could add stamped content at the store. No gate test builds this case, so their passing says nothing.

**Done when** the model test asserts that Dave has no role, one in osis-sync shows a store refusing him, and the model finds no role that no side gives. **Or, for Tess**: accept a plainer, weaker promise, stated in the spec.

Directions, none modelled: go through the sides themselves where the forks held are few, with a bound for a flood and a word on what holds past it; or settle each case further than one step. Whoever built it says the exact answer is NP-hard in general; nobody else checked.

**The text of the second way.** It would replace the second rule of spec/validity.md §5.3 and the three after it (Two and two, the cases, how wide it is):
> A grant **may** give r, and a content part **may** be valid, where it does with each undecided act read as helps it, at each place a rule reads the act; it **surely** does where it does with each read the other way. This is never narrower than the sides are, but may be wider: while a fork stands, a blind store may serve a party that has a role on no side of it, and take its stamps.

What it changes beside today's:
- **Who is served besides**: whoever has a role only if two things hold that no side has together. A administers T and M, and Alice and Eve revoke each other from A. Alice then grants M a role on T, and Eve grants Dave one on M. On the path from Dave through M to T each grant may give, but on another side each. Today that path is refused. By a comment in roles-model (`the_sides_are_enclosed_plain`, not run again) such roles are ten times as many as today, when they stay under 1 in 200 of those a side gives.
- **Who is served today already**: the smallest case above. So the promise changes in width, not in kind.
- **Spent keys** ask the same question, so some keys are kept longer while the fork stands.
- **What goes**: half of §5.3, and in osis-perm `contested`, `given_that`, `Paths::parts` and `Side::Of`, some 150 lines, with 60 of the model.
