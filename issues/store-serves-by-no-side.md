# In an open fork a store serves some who have a role on no side
> Summary: What may be on some side (spec/validity.md §5.3) is wider than the sides, as each undecided act is read by itself. So while a fork stands a blind store serves a party that no side gives a role, and takes its stamps where it might write. Nobody seals it a key, but an end of an actor's keys that it made stays open.
> Priority: low
> Tags: perm, sync, security, spec

Fine for now: a rule one can understand is worth more than a narrower one. What is open is whether a narrower one can be as simple.

**Smallest known case**: Alice and Eve revoke each other from A. Alice lets Dave in, and later revokes Dave. On Alice's side Dave is out, on Eve's Dave never was in. But both acts are undecided, so Dave may have the role. A revoked admin can start a fork at will, and so bring back to the stores everybody let in and revoked by whom it revokes.

**What Dave gets**, at blind stores alone and while the fork stands:
- the thing's grants, and the ciphertext made since. It opens none of it, on either side: whoever revoked Dave replaced the key, and a node seals only to whom its own reading gives a role (`whom_a_store_serves_though_on_no_side_opens_nothing_new`);
- Dave's stamp is taken where Dave may have write, and a delete of what bears it. So Dave can fill room in the unit, but delete nobody else's entries, and no reader takes Dave's.

**What else reads the same rule**, each wider only while the fork stands:
- spent keys: some are kept longer, none goes early (spec/keys.md §9);
- a node that lost its role goes on holding a thing as one kept in a blind store, where it may have a role;
- **an actor's keys: here Dave can read on, and act on.** An end that a node does not come to, made by or sealed to who may be in, is left for another side to replace (spec/actors.md §8 Tended), and here none does. Dave replaced F's keys while in, an outsider heard of that first, and what the outsider writes for F Dave opens, and what Dave signs as F counts there. The rule for ends is to be mended (issues/simplify-successions.md, 2): its question is not one of a store;
- content under another side's key waits (spec/keys.md §10), though the key may be of no side (issues/a-made-up-fork-hides-text.md).

**How wide**: of random worlds with a fork, full of acts nobody honest makes, there is about one role that may be and that no side gives for every 15 that one gives (roles-model `tests/sides.rs`, which also checks that none of these is left out).

**Directions for later**, none modelled: go through the sides themselves where the forks held are few, with a bound for a flood. Telling two cases apart for each grant that undecided takings are on and rest on leaves less than half as many in those worlds, at the price of a rule with many exceptions. The exact answer is said to be NP-hard in general; nobody checked that.
