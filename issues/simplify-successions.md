# Simplify actor successions and clear opaque-actors blockers
> Summary: Cut avoidable complexity from succession rules (lower vs read-only rotation, rival vouches, arrival-time persistence, outsider fetches of `told`) and clear the remaining bugs on this branch.
> Priority: normal
> Tags: perm, keys, engine, sync, security, spec

The succession and authorship rules in `spec/actors.md` are where almost every subtle bug on `plumb-opaque-actors` lives. Simplifying those rules before building further is cheaper and safer than patching around them.

The rules are in spec/actors.md §2 to §5 and §8, spec/validity.md and spec/permissions.md §2.3; why they are so: notes/studies/succession-rules.md; the model: core/test/roles-model.

## What is left
1. **Two sides of an open fork replace the same keys without end**: the rules of spec/actors.md §8 do this, not the build. Ann and Ben, admins of A, revoke each other, and each replaces F's keys. Cat heard Ann first and Dan heard Ben first, so each trusts that side.
   - Cat holds the keys of both ends. For Cat, Ben is out, so Ben's keys are due (*a key of an end*, *made by one who is in*). Cat makes a set of both, sealed to Ann. For Dan, Ann is out, so that set is due, and Dan makes the next, sealed to Ben, and so on.
   - Were only the ends due that a node comes to, as `settle.rs` has it, that case rests. But the first succession one of them makes for another reason names both ends and starts it again: roles-model, `settle::two_sides_of_a_fork_come_to_rest`, by hand; it runs for minutes. And nobody would then end a rival left by one who is out.
   - core/perm's `net.rs` and the engine do as the spec says; `settle.rs` asks only of the ends a node comes to. Failing: `keys::sides::a_fork_behind_an_actor`.
2. **The read key of a set that was put out is handed on.** Spec/actors.md §7 has the seeds of *earlier read keys* stand under A's read key. Mallory, out, made a set sealed to Dan. Dan replaces it with the honest one, putting it out, and then hands its read key to all of A, Ann among them whom Mallory had shut out. So Ann opens what was written for Mallory's side. Asking for the read keys of sets on the lines of current ends alone (`Actors::goes_by`) would end it. Failing: `actors::one_revoked_who_goes_on_making_things_up_gets_nowhere`.
3. **Handing over in the engine**: `osis_keys::hands_over` says what and to whom, and nothing calls it. A node that is out loses A soon after, so it has to be asked in the batch that shows it to be out (`keys::act::finish`).
4. **An unsettled fork of n ends** that came in one batch costs n², made by whoever holds a replaced key: 10.8 s in a debug build for 1,000, 0.04 s for 100. It is `Actors::renew`: `Unit::moved_since` asks each of n keys at each of n ends (`Form::asked`), and `Auth` holds n answers for each key. Direction: share the list of what replaced the set the keys came of, less each key's own ends, and compare that once. Then `counts` at 1,000 of each shape, that one among them.
5. **An admin replaces all keys where the read key alone is due** (spec/actors.md §8 Who): so a reader's new keys still cost a vouch on each thing the actor wrote, wherever an admin's node is the first to act; only a writer gives the write key again. `attack::a_readers_new_keys_cost_the_others_little` is off for that: 7 commits with 2 things, 19 with 8. Giving the read key alone at an admin's node too would end it.
   Not begun: what goes of `told`, and what strangers do by each role of the public (notes/actors.md) for a may-grant grant dated back.
   Four tests above the engine fail, their causes untraced: core/sync `links::a_single_use_race_flipped_by_the_sharer_reads_again` and `.._reaches_its_loser` ("node 1 lost by its view"; since then a link's own leave has a list), `attack_more::a_rival_of_replaced_keys_pushes_nobody_out` ("no key to write under until a rotation is made"), and core/osis `sharing::one_gives_way_for_the_organization_they_act_by` (`None` for `Some(Admin)`; giving way is now a leave dated now).
6. **Lost with who left**: an admin revokes all others, replaces the keys of the thing's actor and leaves, by a list that does not name that revoke (another node of the same actor may do so). The others are back, and nobody in holds the key of an end: 3 of 20,000 honest runs. And where who made the latest rival is gone for good, the others wait for it until a key is due otherwise.
7. The spec's three files are to be cut further where a sentence repeats a rule. Many references in code and notes are to sections of spec/actors.md since renumbered: which it picks is §3.2, forks of keys §3.3, hidden role commits §5.4, words written unasked §5.5.
8. notes/actors.md, vouches.md, perm.md, forks.md and engine-roles.md describe the rules before. Then the issues below go, those solved.

## Beside it
- **Bound what outsiders hold of `told`.** They cannot open it, but where a revoker reaches an outsider alone and is then lost, that copy is all by which those behind the actor get the new keys. So whoever follows the actor keeps it for the sets that are current, and drops it once they are replaced, in place of one for every succession ever (issues/actor-aspects-grow.md). Built with issues/actors-not-things.md.

## Existing blockers to clear alongside this
- Critical date holes (also on `main`): issues/who-left-revokes-dated-before-its-leave.md, issues/what-a-links-text-still-takes.md.
- Newcomer safety: issues/a-revoked-founder-speaks-to-who-comes-after.md, issues/a-thing-counts-as-read-too-early.md.
- Blind-store room during a key fork: issues/a-rival-of-keys-lives-on-at-a-store.md (quota per key set, choice 4 beside 1).
