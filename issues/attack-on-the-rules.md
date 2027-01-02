# What an attack on the rules of counting found
> Summary: The rules of issues/design-pass.md hold between people who have a role by keys of their own. Around an actor whose keys changed they ask its role for its word, and its grant is good for keys long replaced: so honest people leave forks nobody ends, and who once held an old key has every newcomer asked. Also gaps in sides, deputize, history and stores.
> Priority: critical
> Tags: perm, security, spec, tess-call

Each is a story in core/test/actor-model/tests/attack.rs that states what should hold, ignored until it does. Keys between nested actors were left out (issues/keys-between-nested-actors.md).

**Verdict**: to be written as a spec once A, B and C are settled in the model. The rest is wording. Reasons first and sides last held throughout.

## In the structure
### A. An actor's word for its own commits takes a role
Whose a commit is, and whether its author might make it, are two questions. An actor's word answers the first, yet counts only while the actor has the role. So who is out, or no admin, cannot say "that was mine".

1. **Handing a thing over** (`who_handed_a_thing_over_and_then_changes_keys_opens_no_fork`). Nobody hostile, everybody online:
   1. F mints T and makes Olga an admin. F leaves, or Olga puts it out. Both have heard all.
   2. At any time later somebody behind F changes its keys: a lost phone is enough.
   3. F's grant of Olga is in question. F has no role to speak by, and Olga's word rests on that grant.

   **What follows**: a fork is shown to Olga and to every newcomer. Blind stores serve F again, which they had stopped, so whoever was put out gets that back by changing their own keys. Nobody can end it. Where a node behind F had T and was away meanwhile, it takes F's side, as F has a role on that one only, and speaks for it: from then on newcomers are asked. Olga's second revoke ends nothing, nor does letting F in, having it answer, and putting it out again. If F, let in, makes Olga an admin anew by its new keys before she puts it out, stores stop serving it, but newcomers are asked.
2. **A leave, and Olga who lowers F unheard**: the second and third rows of issues/let-in-by-who-had-not-heard.md, When who comes new is asked. Same cause.
3. **An actor deputized and no admin** (`a_deputized_actor_speaks_for_whom_it_let_in`). Honest: F lets Rita in, its keys change, and all behind F are there. Newcomers are asked about Rita, since a word for a grant takes an admin. One who had the grant in time can speak. Else an admin has to lower F, naming Rita.

**Direction**: F's word *for* its own commits, signed with its new keys at the level they took, takes no role. It gives F nothing: who holds the new keys can sign the same commit anew, by any date, and no succession asks about that. What F *ends* goes on taking the role. Tried as a patch of one line: the hand-over, the honest leave and the third row all end with no fork and no store serving F; the hostile twin (old keys make Olga an admin, who puts F out) stays a shown fork, as F does not speak for it. The other stories held, and 1200 random plays found nothing; but no honest node writes such a word unasked there, so that is weak evidence. To settle: a node behind F has to remember what it signed on a thing that it left, and get its word there.

### B. A grant to an actor is good for its replaced keys
4. **A made-up leave, again and again** (`letting_an_actor_in_anew_ends_made_up_leaves`). Mallory was once behind F and holds its old admin key. F may have read alone on T, and Mallory never had a role there.
   1. She signs a leave of F's. Newcomers are asked.
   2. Olga puts F out and lets it in anew. That settles it.
   3. Mallory signs another, dated since. Newcomers are asked again, for every thing that F has a role on, for as long as she likes.

   Shown. Olga ends each one, and the next only by leaving F out. So the way out in issues/let-in-by-who-had-not-heard.md does not last. Made-up grants by a deputized F go the same way.

**Direction**: a grant names the successions of its actor that its writer had heard of, and gives nothing to keys that these replaced. Tried as a patch: from the second leave on nobody is asked. Honest late writes by those keys then need a word. Where F is the only admin there is nobody to write such a grant.

5. **An answer falls with what it should end** (`an_answer_ends_also_what_puts_its_actor_out`). By F's old keys Mallory makes Dan an admin, and he puts F out, naming that, dated before the keys changed. The answer rests on F's role, so the two are a fork: newcomers are asked though F answered. Shown. An admin whom Dan did not put out ends it by putting both out and letting F in anew (`an_admin_that_is_not_put_out_too_ends_it`). Where Dan puts out every admin, nobody does. That last is no worse than a revoked admin who dates back a revoke (notes/convergence-design.md, What cannot all hold), and likely beyond any rule. But "an answer ends what old keys made up" is true only of what leaves F its role, and the spec has to say so.

### C. Sides are kept for each commit, and chosen for all at once
6. **A side that nobody can choose** (`a_side_that_others_are_on_can_be_chosen`). F let Rita in; by old keys Mallory has F revoke her. Olga keeps the one and leaves out the other. To who has no side yet the fork is one choice for both: kept, Rita is revoked; left out, she was never in. So rule 6 finds her no side, she cannot pick one, and a blind store refuses her. It lasts until F answers, for good where nobody can.

**Direction**: where sides are looked through (rule 6, a user's choice, whom a store serves), go commit by commit, or ask for each act what may stand, as spec/validity.md §5.3 does for stores. The first grows with the number of made-up commits; a bound that is reached must not read as "yes", as the model's does.

## In the wording, or not carried over
7. **What a newcomer hears first is taken for a side.** A hostile peer or store picks the order.
   - **Keys** (`a_rival_end_shown_first_shuts_nobody_out`): shown Mallory's rival of F's keys first, a newcomer let in by F's new keys has no role at its own node, and is not asked. With all at once it has. It is shown, and its user can choose. The README says that who has had no role yet has no side; the model does that for commits and not for ends.
   - **A thing and an actor's keys are two units** (`what_comes_first_to_who_is_new_says_nothing`): thing first, a made-up admin stands; keys first, the user is asked. F's answer ends both.
   - **Direction**: a side begins with the first complete pass of the thing and of the keys of the actors on it. "Together" has to be defined by that, not by batches.
8. **A store goes by the end it heard first** (the same story): it refuses whom F's new keys let in. issues/design-pass.md has it serve all sides of a fork of keys. The model lacks that, so nothing shows that it works.
9. **Who has left goes on letting people in** (`who_has_left_lets_nobody_in`): a deputized actor that left grants by today's date, and it counts, unshown, until an admin lowers it. Closing (spec/permissions.md §2.5) does that, and is in neither the design nor the model.
10. **History leaks three ways**:
    - a deputized grant dated before the admin's is "the first", and gives history (`a_deputized_grant_dated_back_gives_no_history`);
    - an earlier grant with history counts on after its actor was put out and let in anew without (`who_was_put_out_and_let_in_without_history_has_none`);
    - the rule by which one side reads alike tells every reader all earlier data keys (`nobody_without_history_is_told_earlier_keys`), so the mend of issues/a-made-up-fork-hides-text.md undoes grants without history.

    **Direction**: history is given by an admin's grant alone, since the last time the actor had no role; and keys are told to who has it.
11. **A clock set back undoes what an actor did** (`a_clock_set_back_undoes_nothing`). Honest: Mallory, in, had F revoke Dan, and Ann and Olga received that days later. Ann's clock is then set back to between the two, she puts Mallory out and replaces F's keys. By that date nobody had the revoke in time, Ann's own node included, and her answer ends it: Dan is an admin again for everybody, unshown. Stamps above all that the writer holds (spec/crdt.md, Next stamp) narrow this to what was received later than it was written. A receiver whose clock is ahead gives the same by argument, unless the actor names it. **Direction**: who makes a succession judges what it had by the order at its own node, not by a clock.

## What the model leaves out or passes over
- It has one clock, right for everybody, so 11 is out of reach of its search. Arrival and date are the same number there.
- The random plays have no deputized grants, stores or data keys: 3, 6, 8, 9 and 10 could not be found by them.
- A founder who is put out was a story already, which took the lasting fork for a good end, as nobody is asked (`a_founder_long_gone_asks_nobody_anything`).

## Held
- **Passing over known faults hides no other kind** in what was searched. With nothing passed over as `known`, 2400 plays each of `l` and `s` beyond the first 400 found 12 commits that count and should not, in all of which an honest list had been written unheard: case 1 of issues/let-in-by-who-had-not-heard.md. With `lowered` off, 2400 each of `h`, `v` and `r` found 2, both its third row.
- **No silent disagreement was found, but by 11**, asked more strictly than the model's checks do: two nodes with the same commits that read otherwise both show a fork; a node started anew from its commits reads alike or shows one (120 plays each of `h`, `l`, `w`, `r`, `s`; 64 short ones each of `n`, `t`).
- **Made-up grants after an answer**: one answer ends all that the old keys make up later, but for 4 and 5.
- **Each rule earns its place**, but for `Chain`, which the README says is none. A might let some go: the word of a lowering's list (`Immune`) is there as a lowered F cannot speak, and it is what lets in case 1. Not tried.
- **What has to outlast a restart**: what a node went by and when, since when it had a role, what its user chose, what it trusts, and what it passes over behind an actor. All are its sides.

## For Tess
1. May an actor that is out still say which commits were its own (A)?
2. Is it enough that 5 ends by an admin's act, and not at all where every admin was put out?
