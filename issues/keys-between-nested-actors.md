# An actor's keys where another actor has a role behind it
> Summary: What the rules of the design pass get wrong or leave about who gets an actor's keys, found by core/test/actor-model and by an attack on it. Two honest people who read a leave otherwise replace an actor's keys for ever; the provisional rule on another side's end lets an admin who was put out read on, and who is out on every side; somebody left out stays out though somebody there has the keys; one act can change the same keys many times over. Most have a mend that was tried.
> Priority: critical
> Tags: keys, perm, security, tess-call

F is an actor behind which is X, H one behind which is Y, and H has a role on X. Stories are in core/test/actor-model: `tests/attack_keys.rs` (the attack) and `tests/stories.rs`. They state today's outcome, so a mend turns them over. The mends, and what they cost: notes/studies/nested-keys.md.

## 1. It does not come to rest: a role in question
No ring, no two sides of admins, nobody hostile. F has a role on Y. Ann writes Y and is not behind F; Ben is an admin of X and of Y.
1. Pat, behind F, has F leave Y. Ann hears of it.
2. Ben, not having heard, puts Pat out of X, and F's keys change. Only then does he hear of the leave.
3. All meet. The leave is signed by replaced keys: Ann had it in time and keeps it, Ben leaves it out. To each the other is in, and H has one set of keys.
4. Ben seals H's keys to F. To Ann F is out, so they are due and she replaces them. Ben seals the new ones to F. And so on for as long as both are online.

Run: `a_leave_in_question_has_two_honest_people_change_keys_for_ever`. Found by a random play that the searches before had passed over as slow (`SEED=1685` of `plays`), where three actors turn round so together. Each turn also asks for an answer on every thing that H has a role on. The fork of Y is shown; that keys go round is not. An admin of Y ends it by putting F out or letting it in anew. Somebody hostile can set it off: whoever was behind F, with a leave by its old keys that one writer of Y is shown before F's new ones.

**Cause**: another side's end is told by whom its succession was sealed to. Here the end is the node's own, and the other side adds to it. **Mend**: who sees that whoever made an end left F out by a lowering that is in a fork, and that does not count to them, adds no seal for F. Tried: it rests, and F is without H's keys until the fork ends, on both sides.

## 2. Another side's end: the provisional rule leaks
Ann and Olga are admins of X and of Y, and put each other out of Y, neither having heard. Each side has its own keys of H. X is not forked, and F has one set of keys. Were each side to replace these because they are sealed to the other's end of H, that would never end. So in the model a seal to another side's end of H makes nothing due, as long as everybody whom that end is open to is in on some side.

What it opens, all run:
- **A side can be made up after the revoke** (`a_side_made_up_after_the_revoke_opens_what_comes_later`). Ann puts Mallory, an admin of Y, out. Mallory then dates a revoke of Ann back, and makes her own end of H. Now she is in on some side. One writer of X who hears of her end before Ann's seals F's keys to it, and Ann, who sees that Mallory opens them, leaves them. So whoever was an admin of Y can read X on. With no such rule Ann replaces them. Shown as forks on X and Y, but not that Mallory reads. Ended by who ends the fork of Y, or by that writer's user picking Ann's end.
- **Out on every side, and reads on**, with everybody honest: the rule asks only whom the succession itself was sealed to, and only one thing deep.
  - Olga lets Pat in on her side after she made her end, so the seal is a later one. Both then put Pat out, and Olga is lost before she replaces anything (`who_was_let_in_on_the_other_side_and_is_out_on_both_reads_on`).
  - K has a role on Y on Olga's side only, and Pat is put out of Z, the thing behind K, where there is no fork at all. Olga is lost (`who_is_out_two_things_further_in_reads_on`).
  - Ann holds F's keys in both and finds nothing due. It lasts until they change for another reason. The fork of Y is shown, but not that Pat reads.

**Choice for Tess**: who is in X by H alone, while Y is forked and both sides have sealed F's keys: read on, with the leaks above (today's rule, `two_sides_behind_one_actor_come_to_rest`), or get no new keys of F's until the fork ends (**recommended**: nested-keys.md, Given by two sides).

## 3. Left out for good, though somebody there has the keys
Ann is an admin of X and reads Y. She has heard that Mallory is out of Y, and not of H's new keys, so she gives F's new ones to everybody but H, and is lost. Olga has replaced H's keys and is in X by H alone, to read. Ben, an admin of X, holds F's keys and could seal them to H. He does not: who is not behind H does not add a seal that was left out, unless H was let in since. Honest people, no fork, nothing shown. Ben ends it only by granting to H again, or with F's next change of keys. Run: `who_was_left_out_stays_out_though_somebody_there_holds_the_keys`.

**Mend**: nor where H's keys have changed since.

## 4. One act changes the same keys again and again
Three things whose actors have roles on each other at mixed levels: one revoke, and its writer alone makes 7 successions for 3 actors (`one_act_changes_the_same_keys_again_and_again`). Of 100 random layouts the worst were 13 for 4 actors and 21 for 5; one play took 33 (`SEED=1453` of `plays`), which the model's limit of writes reports as never resting. It does rest. Each of these asks for answers on every thing the actor has a role on.

**Cause**: a key is found due only once what it was sealed to is gone, level by level. **Mend**: replace with a due key all that lead to it and that one may replace, at once. Then no layout run took more successions than it has actors.

## 5. Who is not behind H goes by whoever was first
Ben is the only admin of X. Mallory, put out of Y by everybody and with no fork there, makes a rival of H's keys from the old ones. Run: `who_is_not_behind_an_actor_seals_to_whoever_was_first`.
- Ben hears hers first: Mallory opens all F's later keys, and Olga, who is in, none. A peer that picks what Ben sees can bring this about. So can Mallory with no help, by making her end before she is put out.
- Ben hears both at once: he seals to both, and the model lets either open it. Mallory reads, and so does Olga.
- It is shown to Ben as a fork of H's keys. Only his user ends it. Somebody behind both H and F who can write X replaces F's keys after each change of his, which keeps Mallory out.

The first is the root limit (notes/studies/actor-keys.md, The root limit): Ben cannot tell. The second is not: spec/actors.md §7 seals to all current keys **together**, so that a rival opens nothing. **The spec has to keep that**; then nobody of H's opens it until Ben's user picks. Run so with the mends, of 600 plays of honest people the 595 that finished in 15 s rest with nobody shut out.

The data key of any thing where H has a role has the same question, and the model does not have who replaces data keys.

## 6. An admin who is in keeps new keys to herself, unshown
Mallory, an admin of Y, replaces H's keys and seals them to nobody. Ann, who minted Y, and everybody else behind H lose them, and with them X. No fork is shown, as there is one end. It ends when Ann puts Mallory out; who goes by Mallory's end outside of Y stays with it (5). A hostile writer cannot do it to admins. Run: `an_admin_keeps_new_keys_to_herself_and_it_is_not_shown`.

**Cause**: the model lacks a rule of spec/actors.md §8, that a key is due where who is to have it does not open it. **Mend**: take it over, or show it. Not tried.

## 7. A made-up rival costs a change of keys each
Who is out makes rivals of F's from the old keys, each sealed to Ann too. Ann joins each with new keys, and all that hang on F's change with them: 5 rivals, 5 changes of F's and of H's (`each_made_up_rival_costs_a_change_of_all_that_hangs_on_it`). Nothing bounds it.

**Direction**, not tried: a succession that joins a rival to an end that is good itself gives no new keys, so nothing hangs on it.

## 8. The revoker is lost between two things (a known limit)
F has read on Y. Ann puts Mallory out of X and replaces F's keys. H's were sealed to F's old ones, so Mallory opens them, and Ann may not seal the new ones to H until somebody of Y's has replaced its keys. She may not do that: F only reads Y. If she is lost then, whoever is in X by H alone has no key of F's until somebody who holds one is back. It leaks nothing. Story: `who_is_in_by_the_other_thing_alone_waits_for_the_revoker`, with the other way beside it.

The same where F has several ends and nobody left can replace one that is due.

## Settled by a rule
**Nobody in holds the newest keys**: as F, Ben puts Olga out of Y and replaces H's keys; Ann, not having heard, has F leave Y by a list that cannot name that. Olga is in, and the newest keys of H are Ben's alone. **Who made the keys of an end and hears that they are out seals them to those who are in**, who then replace them together with their own. It needs no role, as whoever opens a seed checks it against the key. Story: `crossed_revokes_leave_nobody_in_without_a_key`.
