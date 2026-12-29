# Simplify actor successions and clear opaque-actors blockers
> Summary: Cut avoidable complexity from succession rules (lower vs read-only rotation, rival vouches, arrival-time persistence, outsider fetches of `told`) and clear the remaining bugs on this branch.
> Priority: normal
> Tags: perm, keys, engine, sync, security, spec

The succession and authorship rules in `spec/actors.md` are where almost every subtle bug on `plumb-opaque-actors` lives. Simplifying those rules before building further is cheaper and safer than patching around them.

The rules are in spec/actors.md §2 to §5 and §8, spec/validity.md and spec/permissions.md §2.3; why they are so: notes/studies/succession-rules.md; the model: core/test/roles-model.

## What is left
1. **An unsettled fork of n ends** that came in one batch costs n², made by whoever holds a replaced key: 10.8 s in a debug build for 1,000, 0.04 s for 100. It is `Actors::renew`: `Unit::moved_since` asks each of n keys at each of n ends (`Form::asked`), and `Auth` holds n answers for each key. Direction: share the list of what replaced the set the keys came of, less each key's own ends, and compare that once. Then `counts` at 1,000 of each shape, that one among them.
2. **Two controls that show nothing**: core/perm's `honest::controls` reads the same with `sides` or `least` of `Rules` off, as its crowds seldom go on beside an open fork of grants, and count no words. What fails without them is `settle::two_sides_of_a_fork_come_to_rest` (roles-model) and `attack::a_readers_new_keys_cost_the_others_little` (engine). `live` at full size was not run since.
3. **What goes of `told`** is not looked at again.
4. **Lost with who left**: an admin revokes all others, replaces the keys of the thing's actor and leaves, by a list that does not name that revoke (another node of the same actor may do so). The others are back, and nobody in holds the key of an end: 3 of 20,000 honest runs. And where who made the latest rival is gone for good, the others wait for it until a key is due otherwise.
5. The spec's three files are to be cut further where a sentence repeats a rule. Many references in code and notes are to sections of spec/actors.md since renumbered: which it picks is §3.2, forks of keys §3.3, hidden role commits §5.4, words written unasked §5.5.
6. notes/actors.md, vouches.md, perm.md, forks.md and engine-roles.md describe the rules before. Then the issues below go, those solved.

## Beside it
- **Bound what outsiders hold of `told`.** They cannot open it, but where a revoker reaches an outsider alone and is then lost, that copy is all by which those behind the actor get the new keys. So whoever follows the actor keeps it for the sets that are current, and drops it once they are replaced, in place of one for every succession ever (issues/actor-aspects-grow.md). Built with issues/actors-not-things.md.

## Existing blockers to clear alongside this
- Critical date holes (also on `main`): issues/who-left-revokes-dated-before-its-leave.md.
- Newcomer safety: issues/a-revoked-founder-speaks-to-who-comes-after.md, issues/a-thing-counts-as-read-too-early.md.
- Blind-store room during a key fork: issues/a-rival-of-keys-lives-on-at-a-store.md (quota per key set, choice 4 beside 1).
