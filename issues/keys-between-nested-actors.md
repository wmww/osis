# What the rules on an actor's keys leave
> Summary: Rules 9 to 14 of core/test/actor-model can't be written as a spec yet. By a join of old keys, whoever was put out does as the actor whatever it may, everywhere, for good. Honest people who write at the same moment join ends for ever, as each takes another end for the one that stays. Keys that lead to bad ones stay where nobody can replace the bad ones. Also ways an insider shuts somebody out, what was known before, and what a spec writer would have to ask.
> Priority: critical
> Tags: keys, perm, security, tess-call

F is an actor behind which is X, H one behind which is Y, and H has a role on X. Mallory lies. The rules: core/test/actor-model/README.md, The keys of an actor. Stories: its `tests/attack_keys2.rs` for 1 to 5, `tests/attack_keys.rs` for the rest. Why no other foundation does better: notes/studies/nested-keys.md. **Run** = in that model, **argued** = not run.

## 1. A join of old keys gives who was put out all that F may
Run: `a_join_of_old_keys_gives_who_was_put_out_all_that_the_actor_may`. Mallory was an admin of X while F's keys changed once (from the first to a), and is put out (b comes in place of a). All have heard. She makes a rival r of the first keys, and a join of a and r that leaves r's. By r's key she signs, as F, a grant to herself on T. It counts at every node, for who is new too, and no word is asked.
- **Why**: no succession asks. That of a does not, as the join came of a. That of b does not, as the keys that signed came of r and the first alone. "What these came of" (rule 1) has one meaning for the line of an end and another for its keys, and the model takes for each the one that asks less.
- **Who**: anybody put out who had F's keys through one change of them, at any time later, for write as for admin (argued). Shown is a fork of F's keys, not that act.
- **Ended** by nobody: letting F in anew on T does not stop her from doing it again (run). Only leaving F out does.
- **Structure or wording**: wording, as far as seen. **Direction**: one meaning of "came of", for a succession that gives no keys.

**The same hole from below** (`who_only_writes_joins_ends_for_admin`): nothing says who may join ends of different admin sets, and the model lets a succession for write do it. Mallory, lowered to write, joins the admin's end with a rival she made by the admin key she had before. Who reads T and is not behind F goes by hers alone, as F's admin, and no fork is shown. It lasts until an admin of X hears and replaces F's keys. **Direction**: as spec/actors.md §2 has it, a succession for write names sets of one admin set.

## 2. Who writes at the same moment joins for ever
Run: `two_who_take_another_end_for_the_one_that_stays_join_for_ever`. Two honest people, two things, two grants to actors. Ben is in X by H alone, Olga is in X and Y. An admin put somebody out of X and was lost. Both replace F's keys and H's at once. Each leaves H out of F's, as H's old keys were bad. Then:
- Olga opens both ends of F, and Ben only his own. So each has another end of F's for the one that stays, and with it another end of H's: the one that leads there.
- Each writes the join of H's two ends that leaves their own. The two joins are two ends again. So at every exchange, for ever, if they go on writing at the same moment. One after the other, they are done at once.

**The step of the argument that fails** (README.md, Why it comes to rest): "after an exchange all judge alike". Which end stays is chosen "among those that open to them", and what opens differs between people exactly while somebody is left out. That those who replace F's keys can't replace H's, or not yet, is what keeps it so.

`TOGETHER=1 SEED=167` is the same: one person, in X by an actor alone, does not open the end that the other four take. `TOGETHER=1 SEED=149` has the same split in its first exchange: two of those in X by H alone give new keys where two others join. Whether it goes round was not seen, as an exchange takes many minutes.

**Can any rule without an order rest?** Argued: not one that makes one end of several. Let two people be each other's mirror image, as here but both with an end of their own. A rule that looks at nothing that tells the two apart does the same for both. So both put their own in place of the other's, or both the other's in place of their own, and the next state is a mirror image again. What is left:
- **Leave several good ends standing**, and join nothing until a key is bad. That may rest with no order, and F then has several keys for as long as nobody is put out.
- **An order that all compute alike from the commits**, over all ends, whoever opens them. Who does not open the one that stays waits to be given it. It is enough to say which end stays, not who writes: any number of joins that leave the same keys change nothing.

**Direction**: the second. Tried by leaving out "that open to them", and nothing else: 167 rests, and so do all of 224 random layouts of two or three things, of which 9 did not in 6 exchanges; and 1,600 others, in 7. That is no proof: what comes of it where the end that stays is a liar's, or nobody is left who opens it (4), is not asked.

**The order itself cannot be had as it is written.** "An order of people that is the same for all" takes that all know who made an end. They don't: who is behind an actor sees who wrote one step in, and no further (spec/actors.md §6), so for an end made by H the people of X see H. The model reads the person from a field "which no reader knows" (`Commit::by`). In those layouts an order by the ID of the succession rests as well. But by IDs F's end may be one person's and H's another's, and then neither is good: whoever is unlucky so each time does not rest (argued). What all that one person made at once has in common, and everybody behind any of these actors sees, would have to be new in the format, and whoever sees it on two actors learns that they belong together.

## 3. A key that leads to a bad one stays where nobody can replace the bad one
Run: `a_key_that_leads_to_one_that_nobody_can_replace_stays`. Everybody honest. Ben alone could replace H's keys, and leaves Y. Ann, the admin of X, reads Y and sees that H's keys are open to him, and by them F's. She could replace F's, and does not. So Ben goes on opening all that is new in X until somebody else is put out there.
- **Why**: the rules and the model differ. By 9 a key sealed to a bad one is bad, and by 10 it goes. In the model what leads to a bad key goes only where who finds it replaces that key too.
- The last admin of a thing leaving is enough. The checks excuse it (`check_ends`, `stuck`), and nothing said so.
- **As the rules say** it costs that who is in X by H alone is left out, for good if Y has no admin. That may be why it is so. Structure: one of the two has to be given up, and be said.

## 4. Who is in by an actor alone is easily shut out
Three ways, all unshown. Nobody who is in X by their own key as well is touched, but that is the lesser part: to let in the people of a thing is to grant to its actor.
- **Said that H's keys were not good** (rule 14, second part). She waits, as for an honest one. Whoever holds F's keys and is behind H too sets it right unasked. Mallory has to be in X.
  - **With nobody hostile** (`who_waits_for_keys_waits_until_they_put_out_who_made_them`): Ann says so honestly, puts Pat out, and is lost. Olga, an admin of X by H, is the only one left, and holds the keys before these. She waits for ever, and F has no keys that anybody opens. Only putting out Ann ends it, and nothing tells her so.
- **A seal that opens nothing** (`a_seal_that_opens_nothing_shuts_out_who_is_in_by_an_actor`). Mallory, in X, seals junk to H. Only those behind H can tell, and all others take H for served, so nobody gives it the seed, not even who would set right the case above. It ends when F's keys change next or she is put out.
- **An end that opens to her alone.** Mallory, an admin of Y, makes a rival of H's keys and gives it to nobody, or to somebody who is out. Who has a role on Y, but not that for admin, cannot tell, and leaves H out of F's keys for its sake. An admin of Y passes over it, but does not hold it, and so cannot join it. It ends when she is put out of Y. Run: `plays`, `LIES=2 SEED=8106`.

**Direction**: who is left out, or opens nothing, can say so where those who hold the keys see it.

## 5. A side taken on one thing comes late to the others
Run: `a_side_taken_behind_an_actor_comes_to_the_other_things_late` (found as `KINDS=u SEED=20864`). Ann and Ben put each other out of X, and Ben Pat. Pat hears of both at once and is in on Ann's side alone, so takes that (rule 6). Who made each succession of F's is worked out before that side is taken, and not again until the node hears something else. Until then Pat goes by Ben's keys of F too, and a word they write by that stays. T read by itself goes by Ann's alone.
- **The model, not a rule**: where it goes round once more after the sides are taken, the seed and all stories pass (tried, not kept). But no rule says it, and a spec has to. Where X and Y have roles on each other, a side on X moves which keys of F's count on Y, by that who is in there, and so the side on X. In which order sides are taken there, and that it ends, is open.
- A reading from nothing may still come out otherwise than what the node had (README.md, How the rules were read, `FRESH=1`). So a thing read by itself reads as all do only from what is kept with each actor, which must be exact after a restart.

## 6. Who is in question gets no new keys (provisional)
Ann and Olga, admins of X and of Y, put each other out of Y, neither having heard. X is not forked and F has one set of keys. Were each side to seal these to its own end of H and replace what the other sealed, it would never end. So H gets none of F's new keys until Y's fork ends. The same where the role itself is in question: F leaves Y, and F's keys change before everybody has heard of that.
- **The price**: who is in X by H alone is shut out of what is new there meanwhile, and so may an admin of Y be whom one side puts out, where somebody on that side replaces the keys. Somebody hostile can bring it about by a made-up revoke that one honest writer hears before the true one.
- **The other way**: they read on. Then whoever was an admin of Y reads X for as long as they keep a made-up fork alive, and so may somebody who is out on every side.
- **Ended** by whatever ends the fork. An admin of X can let those people in by themselves at any time.

**For Tess**: is the first the right one? And for a thing's data key, where rest does not need it: leave F out of what is written while it is in question, or have the key replaced at each turn of the two sides?

## 7. Who is not behind H may go by whoever was first
Ben is the only admin of X, and let H in before its keys changed. Mallory, put out of Y by everybody, makes a rival of H's keys from the old ones, or made it before she was put out. Ben hears hers first. Mallory opens all F's later keys, and Olga, who is in, none. A peer that picks what Ben sees can bring it about. Ben's node shows a fork of H's keys, and only his user ends it. Where both come at once, neither opens anything until he picks. Run: `who_is_not_behind_an_actor_seals_to_whoever_was_first_and_to_rivals_together`.

Ben cannot tell: notes/impossible.md, Keys that have been replaced. Where H was let in after its keys changed, no rival from older ones gets a seed, as a grant is to keys (rule 5). Where somebody behind both H and F writes X, they set it right unasked; and an admin of X who can tell ends it for good by letting H in anew.

## 8. Made-up rivals are free to make
Who is out can make rivals of F's keys from the old ones without end. Each costs those behind F one join, and changes no keys (`a_made_up_rival_changes_no_keys`). Nothing bounds how many: issues/resource-limits.md.

## Looked into, and no fault of the rules
`KINDS=u SEED=1003`, somebody new who can't pick the side that a member reads. It has keys in it. Least: `who_was_put_out_goes_by_a_rivals_keys_unasked`. F put Olga out of T. Mallory makes a rival of F's first keys. Olga starts anew: by the true keys she has nothing, by the rival's she is an admin, so rule 6 takes the rival's for her and asks nothing. It is as rule 6 says, a fork of F's keys is shown, and she gains what a rival gives anyway, which no member counts. The fault is the check's: it wants that somebody can come to a reading in which they have no role.

## What held
- **No leak but 3** in 360 plays with up to two who lie, on two or three things (`plays`), beside what an insider or a rival heard first brings about (4 and 7).
- **One after the other, all rest**, in these and in every story.
- **Handing on** (rule 14): a seed is checked against its key, so handing on something else gives nothing, and not handing on leaves those who are in to go on from older keys, where nothing said speaks of them.
- **Whoever is in for a moment**: what they opened goes when they do, but for 3.
- **Whom a succession gives less** is told to those behind F alone (spec/actors.md §7, Told). Whoever that act put out reads it too, as they held that data key. They learn that H's keys were open to somebody and not replaced yet (argued).
- **Data keys** (argued): 4 and 7 hold for them as they are, and 2 does not, as nothing leads to one.

Not looked into: made-up rivals in number beyond what 8 says, and a fork behind a fork beyond what the plays do.

## Could a spec be written from rules 9 to 14?
No. Its writer would have to ask:
1. What "came of" means for a join (1), which sets one may name, and by which keys it is signed.
2. Which end stays, by what that all can see (2).
3. Whether a key is bad where what it leads to can't be replaced (3).
4. When somebody who waits stops waiting, and what "given" means where a seal may be false (4).
5. In what order sides and keys are worked out in a ring, and what of it is kept (5).
6. What "in question" is, to the bit: the model asks a reading with no side and behind no actor, and who is behind H for the ends of H.
7. What "one that is there already waits for a pass" means for a pass that a peer only says is complete.
8. How who is out hands a key on: it is a commit on X by who has no role there. Who takes it, and how many.
9. What of this holds for a data key, and who replaces it when.

**New in the format**: a succession that gives no keys and names the end that stays; for each actor what it was to have, what it got, and by which of its keys; a word that who made an end is in; a commit by who is out that hands a key on; and what 2 takes to order ends.

**Are six the least?** They are six by count alone. 10 holds three (replace, join, which end stays), 14 two (go on from what you hold, or wait; hand on), and how each is read holds as many again that nothing rests without. 13 is 9, asked on a side. 9, 11 and 12 are needed as they are. If good ends were left standing (2), the join would go, and with it 1 and which end stays.

## For Tess
Beside the question in 6: where an actor's keys are open to somebody who left, and nobody can replace them, is every thing it has a role on to shut that actor out, or to go on being read (3)?
