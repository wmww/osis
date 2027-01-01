# In an open fork a store still serves some who have a role on no side
> Summary: What may be on some side (spec/validity.md §5.3) is wider than the sides. So a blind store serves a revoked party, and takes its stamps where it could write, while the fork stands. A revoked admin can start a fork at will.
> Priority: low
> Tags: perm, sync, security, spec

Fine for now: the simple rule below is the one to have, and a better one may be looked for later.

**Smallest known case** (found by the model; no test has it): Alice and Eve revoke each other from A. On her side Eve revokes Frank. On hers Alice lets Dave in, and Frank, who still has his role there, revokes him. No side gives Dave a role. The open reading gives him one.

**What Dave gets**, by reading: the grants and ciphertext made since, but no key, by the revoke's rotation (argued, not tested). Having had write, he could add stamped content at the store.

**The simple rule**, still to be built. It replaces the second rule of spec/validity.md §5.3 and the three after it (Two and two, the cases, how wide it is):
> A grant **may** give r, and a content part **may** be valid, where it does with each undecided act read as helps it, at each place a rule reads the act; it **surely** does where it does with each read the other way. This is never narrower than the sides are, but may be wider: while a fork stands, a blind store may serve a party that has a role on no side of it, and take its stamps.

- It serves also whoever has a role only if two things hold that no side has together. By an earlier count such roles are ten times as many as today, when they stay under 1 in 200 of those a side gives.
- Spent keys ask the same question, so some are kept longer while the fork stands.
- `contested`, `given_that`, `Perm::parts` and `Side::Of` go from osis-perm, and their like from the model.

**Directions for later**, none modelled: go through the sides themselves where the forks held are few, with a bound for a flood. Whoever built today's rule says the exact answer is NP-hard in general; nobody else checked.
