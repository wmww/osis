# In an open fork a store still serves some who have a role on no side
> Summary: What may be on some side (spec/validity.md §5.3) is wider than the sides. So a blind store serves a revoked party, and takes its stamps where it could write, while the fork stands. Known small case, asserted as it is by a model test; no gate test fails on it.
> Priority: critical
> Tags: perm, sync, security, spec

**Smallest known case** (roles-model `what_takes_two_steps_is_read_as_may`, which asserts today's wrong outcome): Alice and Eve revoke each other from A. On her side Eve revokes Frank. On hers Alice lets Dave in, and Frank, who has his role there still, revokes him. No side gives Dave a role: Alice's side revoked him, Eve's never let him in. The open reading gives him one, as "Dave is in only where Frank's revoke falls, and there Alice's grant falls too" takes more than one step to see.

A role put together from sides that differ in two contested grants is given as well (notes/forks.md, Blind stores).

A revoked admin can start a fork at will, so this is not only an accident. spec/sync-store.md (Properties, A revoked writer stops) promises otherwise.

**What Dave gets**: by reading, the grants and ciphertext made since. That he holds no key for it is argued from the revoke's rotation, not tested in this case. Having had write, he could add stamped content at the store.

**Not evidence that it is fine**: the gate's `Fork` and `Split` parts pass because their worlds do not build this case. The model counts 0.2% of roles wrongly given in its random worlds, which says nothing of how often people would meet it or how easily it is brought about.

**Done when** the model test asserts that Dave has no role, one in osis-sync shows a store refusing him, and the model finds no role that no side gives; or Tess accepts a weaker promise, stated in the spec.

**Directions**, none modelled: go through the sides themselves where the forks held are few, with a bound for a flood, and say what holds past it; or settle each case further than one step. That the exact answer is NP-hard in general is the claim of who built it, not checked by another.
