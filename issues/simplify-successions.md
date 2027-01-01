# What is open of successions, words and leaves
> Summary: What of the rules of spec/actors.md and spec/validity.md is built, and what is open, each with its test: things named before anybody saw them, an honest end of an actor's keys left open beside a made-up fork, and two rules thought out for these that are not built.
> Priority: critical
> Tags: perm, keys, engine, security, spec

An actor's keys are replaced by **successions**; a commit by a replaced key counts where a node had it in time or a **word** speaks for it; who leaves a thing signs a lowering of its own grant, with a list. Rules: spec/actors.md §2 to §5 and §8, spec/validity.md §1. Why they are so: notes/studies/succession-rules.md. The model: core/test/roles-model.

## Built
All of spec/actors.md, spec/validity.md and spec/permissions.md, the closing of what one who left may let in by (spec/permissions.md §2.5) among it.

## Open
A proposal that would answer 1 and 2 and replace both ideas at the end, with nothing built on it: notes/studies/whose-commit.md.
1. **Named ahead** (critical). Mallory, still in, signs something and shows nobody, and has a word or a list say its name. Once Mallory is out it shows the thing, and that stands everywhere, with no fork: a grant of admin to itself among others. The word is asked whether it is its author's and whether a lowering struck it, but what it names is not asked about what took its author since.
   - engine `attack_fourth::a_word_said_ahead_lets_nobody_back_in`
   - osis-perm `attack_fourth`: `a_grant_named_ahead_falls_with_the_keys_of_who_named_it`, `what_nobody_had_falls_though_it_was_named_ahead` (content, on main too), `new_keys_named_ahead_take_nobody_along`
   - the smallest story: roles-model `attack.rs`, `what_is_named_ahead_falls_with_who_named_it`
2. **An honest end left open** (critical). Somebody revoked reads new content by it, so it is among the first things the design pass closes (issues/design-pass.md). Beside a fork behind an actor F, "due but not surely" (spec/actors.md §8, Tended) leaves an honest end of F's keys unreplaced, where who made it or is sealed it may be in (spec/validity.md §5.3). Who is outside and goes by that end writes on to it, and takes what is signed with it as F's: whoever holds it acts as F there too.
   - Mallory, an admin since revoked, makes up the fork, and an honest end sealed to Mallory stays: engine `attack_third::an_end_open_to_one_revoked_is_replaced_beside_a_fork`.
   - Alice and Eve revoke each other from the thing behind F. Alice lets Dave in, Dave replaces F's keys, and an outsider hears that first. Alice, not having heard it, revokes Dave. No side has Dave, yet Dave reads what the outsider writes: engine `keys::sides::an_end_by_one_out_on_every_side_is_replaced`.
   - The same where Eve revokes Frank too, and Frank, on Alice's side, is the one to revoke Dave: `keys::sides::an_end_by_one_out_by_a_third_is_replaced`.
3. **Lost with who left**: an admin revokes all others, replaces the keys of the thing's actor and leaves by a list that does not name that revoke. The others are back, and nobody in holds the key of an end: 3 of 20,000 honest runs. Where who made the latest rival is gone for good, the others wait for it until a key is due otherwise.
4. **Two controls that show nothing**: osis-perm's `honest::controls` reads the same with `sides` or `least` of `Rules` off. `live` at full size was not run on these rules.
5. **Cost**: a commit by each of n keys, where the keys' line and an open fork of them are both long, still costs n² small steps to judge (`counts::many_successions_cost_what_they_weigh` says which). Opening them costs n log n.
6. Notes that describe rules before these: notes/actors.md, vouches.md, perm.md, forks.md, engine-roles.md, opaque-for-tess.md. Some references to spec/actors.md name sections since renumbered.
7. **An answer gives a revoked admin its role back**, where its writer had not heard of the revoke and does not name it. That is what a revoke of an admin by somebody unaware does too, with no keys changed (notes/studies/whose-commit.md, What stays wrong): a known loss, not a fault of answers.

## Thought out, not built
**For 1, split `roles` from `content` in lists and vouches, and pend on missing `roles`** (reusing `spec/commits.md §2`'s waiting rule for `basis`):
- A lowering's list or a vouch splits what it names into **`roles`** (role commits, purge requests, and successions—none of which are compacted, expired, or purged) and **`content`** (ordinary content commits, which may be compacted, expired, or purged).
- `content` entries speak only for content deltas, never for grants, revokes, vouches, purge requests, or successions.
- A role commit `W` pends—does not apply, does not count as received in time, and is not vouched for—until every commit and succession in `W.roles` is held. A peer hands `W` on only with what `W.roles` names, as for `basis` and `held beside`.
- **Why this over re-asking transitively with negative "except not held" lists:** avoids conflicting with compaction ("reclaim leaves no trace" cannot distinguish compacted from never received) and adds no new permission mechanism or O(n) re-listing across rotations.
- **Residual trade-off:** a revoked writer may still delay-reveal a single pre-committed ordinary content edit whose hash it fixed while still a writer (same trade-off as `notes/studies/vouching.md` for direct revokes on `main`); grants, revokes, vouches, purge requests, and successions are closed completely.

**For 2, another side's succession** (in the model as `View::aside`, `How::left`; not built elsewhere): behind F, a succession is another side's where who made it is out, but not surely; or is in, and a held cause of it does not stand, but has not surely fallen; or was made through an actor whose keys come of such a one. It is read as absent, and one gone by before is none.
- **It never rests** in 1 of 240 honest runs with two things behind each other's actors; today's rule does in all of them. To see it: in core/test/roles-model, `STORY=1 ONLY="another side's are passed over" RUNS=240`, ignored test `honest_people_come_to_one_reading`. Two admins of A revoke each other apart, and each replaces the keys of A's actor F and of B's actor G. Ben, who writes B, hears both at once. To him both sides are another's, so F's first keys, long replaced, are its end again; he seals G's new key to them, which makes it due, and it is replaced without end.
- **The correction, untested**: a succession is another side's only to a node that has a side of its own in that fork, trusting one of the takings that make it. One with none goes by F's keys as an outsider does, and makes no succession of F until it has a side. To be tried first: Ben alone online for long; Ben hearing one side and then the other; two such forks at once with a side in one; and who then closes the end of 2.
