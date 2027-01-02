# actor-model
> Summary: The model of issues/design-pass.md, which its spec will be written from: where each rule is, what shows that it is needed, how the rules were read, the faults found, what is not in it.

In it: whose a commit is, whether its author might make it, and who gets an actor's keys; levels of keys; several things, and actors behind each other; data keys as far as forks touch them; deputize and links; whom a blind store serves; people long apart or away, some gone for good, whose clocks differ; two who lie. The random plays have no data keys, and of history and links only what stories show.

- `src/world.rs`: commits, successions, names, lines of keys. `src/read.rs`: a reading, from the commits held and the node's sides alone. `src/node.rs`: the sides a node comes to, and what it shows. `src/writer.rs`: what an honest node writes. `src/data.rs`: data keys beside a fork, and blind stores. `src/check.rs`: what is asserted after every step, and at rest.
- `tests/stories.rs`: each rule beside its absence. `tests/search.rs`: random plays, of two sorts: any acts in any order, and scenes that put together what the rules are about. `tests/mint_admin.rs`: what is left of the mint admin's power once its role has ended, which is not solved (issues/mint-admin-gone-forks.md). `tests/attack_keys.rs`: the keys of an actor, in stories and in plays that a reckoning of their own judges, which excuses nothing (`plays`: `RUNS`, `FROM`, `LIES`, `ONLY`; `play`: `SEED`; `TOGETHER`: all write at the same time).
- By hand: `cargo test -p actor-model --test search -- --ignored --exact large --nocapture` (`RUNS`, `FROM`, `KINDS`), `controls` (`ONLY`: one rule), `one` and `nodes` (`SEED`).
- What strikes and upholds what is settled by roles-model's `Case`, with sides asked last. A need that is surely met leaves nothing to ask about what else would meet it.

## Reasons first, sides last
**What no side can hold falls for everybody, whatever else is open. What is left open are the forks, the same at every node with the same commits. A node's sides answer these, and nothing else.** So outside a fork a reading depends on the commits alone. `check_reasons` holds every node to it after every step. Today's order, trust first, fails: issues/design-pass.md, What is wrong until it is built, 6.

What a node has left out stays out, also while some other fork below it is open.

## The rules
Provisional until Tess has seen them. F is an actor with a thing A behind it, T a thing, c a commit by F on T. Two questions are asked of c, each by itself: a word about the one says nothing of the other.

**Whose is it?** About keys.
1. **A succession asks.** Each one on the line of the ends gone by that replaced the key that signed c asks whether c is F's. Nothing else does.
2. **A word settles that for c, against what the word is against.** F's own, signed with its new keys at the level that c was signed at, takes no role, and is against all that its keys came of. Anybody else's takes the role on T that c takes: a vouch is against what it lists, and a lowering's list against every succession of whom it lowers that it does not name.
3. **Without a word it is a fork**, which F may end against c: its answer ends what nobody speaks for. To end is to take, so that needs the role.

**Might F make it?** About roles.

4. **By a grant that stands and no lowering since**, unless that lowering's list, or a vouch by who has the role, names c.
5. **A grant is to the keys that its writer went by, and to what comes of them.** To others of F's, older or a rival's, it gives nothing, but by a word. Where somebody has no side of a fork of F's keys, an admin's grant that stands says which are F's on T.

**What a node makes of it**

6. **Reasons first, sides last.** What no side can hold falls for everybody, and what is left is open. Who has a role only if an open act stands, or only if it falls, goes by that. Their user says of each of the rest whether it stands, while somebody's role hangs on it. A store that has chosen nothing serves whoever may have a role.
7. **A side begins with a role on T**, after a complete pass of T and of the keys of the actors on it. Until then a node goes by the commits, and by all that its user has said, in whatever order these came. From then on, what was had before a succession is kept, and what comes after it is left out.

**What a node writes unasked**

8. **A node speaks, for or against, only of what it had.** For c, where it had c before the succession, by its own order and by the succession's date (who made that one: by its own order alone). Against, as F, where it had T before. Behind F it speaks also for what somebody wrote who is in.

**Who gets F's keys?** H is another actor with a role on A. An end is a set of F's keys that no later succession is over.

9. **A key is good while whoever opens it is in**, directly or through other actors: who made it is in, and it is sealed only to good keys, each a current one of an actor that has the role on A.
10. **Who finds that F has no good end replaces its keys, where they may, and with them all keys that lead to them**, each once, by new random ones. A good key is never replaced: where F has a good end beside others, a **join** is over all of them, and leaves the keys of that one as they are.
11. **A seed goes to each actor that is to have it and whose keys are good**, sealed to all its current ones **together**: who opens one of them alone opens nothing. A succession says too whom it gives less than they are to have, and by which of their keys.
12. **Who was left out is given a seed once what it was for is over**, by anybody who holds the key. So who is in question between two sides that share F's keys gets none until that fork ends: one whose role on A, or whose own keys, some count and others do not.
13. **Each side of a fork has an end of its own where it can**: one that is sealed to somebody who is out on this side, by who knew that, is the other side's. So is one made by who is out by that fork alone.
14. **Who replaces goes on from the ends that they hold.** One made by who is out, or that does not open to who is to have it and does not speak of them, is none to them: they go on from the last before it that they hold, if any. Who made an end and is out hands it to those who are in.

**History** comes by an admin's grant alone, since the actor last had no role. Data keys are told to who has it; to others, those made since they were let in.

### An actor that has no role there
What rules 2 and 8 ask of who is behind F, once F has left T or was put out:
- **Who remembers what**: its node lets go of T as today, and keeps the IDs of the role commits that F signed there and that counted then, F's leave among them. Not content: whoever writes T speaks for that. 32 bytes each, for few commits. It says each again at every change of F's keys, so as long as F lives. Who never had T, or lost that device, knows nothing. To keep the IDs in A, for all behind F, would mend that (not tried).
- **How the word gets there** is open: issues/attack-on-the-rules.md, The road of an actor's own word. In the model it is a commit on T, and the node that wrote it uses what it remembers.
- Whoever repeats a word of somebody else behind F repeats only what they remember: who has let go of T holds nothing to judge it by.

### What such a word gives to who was put out
Nothing that they lack. Who holds F's new keys can sign the same act anew, by any date, and no succession asks about that. Both then need a grant to F before that date and no lowering since, or a list that names them, and a word is no list (`a_word_makes_no_role`). Who holds the old keys alone cannot write one. What is new: commits by old keys that somebody honest listed or vouched for unheard can be made F's by one who is in. The list did that already.

### What a user is shown, and says
- **Shown**: for a fork of commits (F, S), each act that S asks about, with what it does ("made Dan an admin"), and whether it is kept, left out or open.
- **Asked**: of an act, once, whether it stands, whatever number of successions ask about it. Of a fork of F's keys, which end, and that before any act of F's, as it may settle these. Of two or more who put each other out, whose act stands: one of them.
- **Not asked**: what a word has settled; what nobody's role hangs on.
- **What was said holds together**: until a side begins, all answers are taken at once with the commits, so who starts from the same and says the same reads the same (`the_order_of_answers_says_nothing`). Taken one by one, as it was before, the same answers left one with the question and another without. Which questions come may still differ with what was answered first, as an answer settles others: then two have said different things, and each is shown the fork.
- An answer is the node's own. Nothing is written for others.

### What is written unasked and outlives what it was written on
Every act stands by its writer's role. That does no harm where it tells a fact of its writer's own: "I had this before" stays true. It does where it repeats a judgement that may turn:
- **"Who wrote this is in"** (rule 8, by F or by another actor of who is behind it): it stands on T though that person is put out of A by who had it in time. issues/let-in-by-who-had-not-heard.md, second case.
- **A snapshot** carries others' content on its writer's role, for good. The guard leaves out what came after the date of a succession, and a late write that came unmarked stays.
- **A seal, or a data key told**, cannot be taken back: who got it by a reading that turns has it until the next keys.
- **An answer** ends what its writer had not heard of. A word for that, later, brings it back, so it is not for good where somebody speaks.
- **A lowering** is asked for by a person, but its list is made by the node, from what counts there: what it kept by a side of its own, or unheard, it says for everybody (first case of the same issue).

No node lowers anybody unasked. It was so tried, to close who had left and might let others in: a made-up leave became an admin's own act, unshown, and who had come back was put out (`a_made_up_leave_stays_a_fork`, `who_is_let_in_again_stays_in`).

### What each costs
- **Words without a role**: the memory above, and that a hostile twin cannot be told: where old keys made up the hand-over, F is silent, and the fork stays (`nobody_speaks_for_a_made_up_hand_over`).
- **Grants to keys**: what somebody behind F wrote by old keys, not having heard of the new ones, needs a word if F was let in anew meanwhile; before, it counted where it was had in time. And an admin who has heard only of a rival's keys lets in the rival, for everybody, until they see the fork and let F in anew (`who_is_let_in_by_a_rivals_keys_is_who_holds_these`). In return an admin can end a fork of F's keys on T, which nobody could.
- **Each act by itself**: who comes new has to say more, where nobody is left to speak: what their own role does not rest on was decided with it before (`a_new_node_of_an_old_member_is_asked_or_reads_as_she_does`). What may stand is wider than what some side gives: a store may serve somebody whom each side has put out by an act of its own, while the fork lasts (spec/validity.md §5.3 says the same).
- **No closing**: who left and might let others in can do so by any date, until an admin puts them out (`who_has_left_lets_others_in_until_an_admin_puts_them_out`).
- **Clocks**: rule 8 asks a clock of everybody but who made the change. One that is behind at who received c, or ahead at who changed the keys, lets in what old keys made up in between; the other way round, one who had c in time keeps silent. A succession is dated by the clock of who made it alone, not above what is on A as a commit is: else who writes there by a date ahead gives old keys that long (`a_date_ahead_gives_old_keys_no_time`). Nothing goes by the order of a succession's date and another's.

### Kept, though tried without
- **A list speaks against what it does not name** (`Immune`). Words without a role do away with its first reason, that a lowered F cannot speak. The second stays. Two wishes clash, over the same commits: Olga lowers F, and names F's grant of Dan. A succession of F's comes that she had not heard of, dated before that.
  - It was made late by who was put out, to take back what F did. Then the grant should stand, and F's texts too (`who_was_put_out_takes_nothing_back_by_a_date`).
  - It is honest, and old keys made up the grant. Then it should fall (`a_list_lets_in_for_good_what_old_keys_made_up`).

  The rule takes the first: who was let in is seen among the grants, and an admin can put them out, while nobody could give back the texts.
- **`Alone`, `Had`, `Rests`** are the three parts of what "F ends" means: only F, only who was there, only with the role. Each has a story without which it ends something honest.

Gone: that a vouch overrides an answer (`Over`), which follows from 2 and 3, and that an answer repeats the one before it (`Chain`), which saved bytes alone.

### The keys of an actor
How each is read:
- **All of it is judged by a node's own reading, but for what is in question**: that is what is open to who knows nothing but the commits, so it is the same for everybody. One's own forks do not do: who is behind H knows which of two ends is Mallory's and sees no question, where others do (`who_is_in_question_to_others_has_nobody_change_keys_for_ever`). Who goes by several ends of H's, of which the grant to H is to some, has it in question too.
- **Whether who made an end is in** can be told by who is behind the actor that they came by. To others it is its keys that say so, and once these are replaced nothing does. So whoever can tell gives their word for the end, as for any commit by replaced keys, once.
- **Who is not behind H** cannot tell one end of H from another, so none is out of date to them for a rival. They seal to the keys that the newest grant to H is to, as rule 5 has it: no rival made from older keys than those gets a seed. Where that leaves several, they go by what came first. Nor can they tell why H was left out: to them that is over once H has other keys.
- **Left out stays so down the line**: a new key leaves out whom all that it replaces left out.
- **What another side went on from is this side's end still.** Who goes by a rival of H's keys takes what is done by H's own for another side's, and not for the work of somebody who is out: a fork of H's keys is a fork as any, and shown.
- **Levels** go each by itself: a seed for read may go where that for admin may not.
- **A seal to several keys together is good while one of them is**, as whoever opens it has that one. An actor that no longer opens it by its current keys alone is given another.
- **The end that stays** in a join is, of several good ones, that by the last of those who made them, in an order of people that is the same for all. They write the join; where an end is open to who is out, anybody does. All who can tell know which it will be, among those that open to them, so what is sealed to one that will not stay is not good from the start, and not only once the join is there.
- **A key that is there already is given to new ones only after a pass**: whoever made H's new keys seals F's older ones to them once others could answer, as another end of H's may be the one that stays, and a good key of F's would be spoiled with it. What is made at once is sealed to each other at once.
- **A join** asks only about commits by the keys that go. It is another side's, or nobody's, where the keys that stay are.
- **Who is in by an actor alone waits** where the keys speak of that actor. Were they to go on from older keys, two such people would do so in turn for ever. So an admin who says falsely that H's keys were not good keeps F's from those who are in by H alone, until she is put out. Who is in by their own key waits for nobody, as nothing can be wrong with theirs.

**The price of 12**: somebody who is in on one side, or in A by H alone, has no new keys of F's while the fork lasts. Who is out can bring that about by a made-up revoke, where somebody honest heard it first and replaces the keys.

**Data keys** are the same but for who and when, which is not modelled: any writer of T replaces T's before their next write, by 9 to 11. Nothing is sealed to a data key, so none leads to another and there is no ring. 12 is not needed for rest there, as nobody replaces one but to write: without it two sides behind F who both write T replace its key at each turn; with it F loses what is written on T until the fork ends. That choice is open.

#### Why it comes to rest
**Holds only where people write one after another.** At the same moment it can go round for ever: the second step is false, as what opens differs between people, and the order of people cannot be told (issues/keys-between-nested-actors.md, 2). The argument: let no role commit come any more, no reading of who is in change, and every write reach everybody at some time. Writes may be made apart, and all at the same moment.

- **What is good stays.** A good key is sealed to good ones only, none of which is replaced: 10 replaces what is not good and what leads to that, and a join touches no keys. Nothing that may yet go is added to it, as a seed of an older key waits for a pass.
- **Each exchange gives one more actor a good end.** Who can replace a key sees all that it leads to, so after an exchange all judge alike. Of those who then replace keys before they hear of each other, take the last in the order of people. What that person wrote at once is sealed to good keys and to each other alone, and theirs is what stays of every actor that they replaced.
- **Who is in question is left out once**, and every later key says so again, by 12. So two sides take one turn each.
- **Who finds themselves left out without a word** goes on from older keys once, and their new key speaks of everybody. Only somebody who lies makes a key that does not.

So it ends after no more exchanges than there are actors and levels, and two turns for each actor in question. Run: of 77 layouts of two or three things whose actors read each other, with five people who all write at the same moment, each rests within 6 exchanges (`who_writes_at_the_same_moment_comes_to_rest` has two). Without any one of these it goes round for ever, and each was found so: that a join gives no new keys; which end stays being known before the join; the pass before an older key is given to new ones; that who was left out for a reason waits; that nobody passes over an end that others go by, unless they can put another in its place.

**What one act costs**: one succession for each actor that leads to what it changed (`spread`). Each person who hears of the act before hearing what others did writes as many again, and these are joined. So nobody but the author of an act replaces before a complete pass.

## Where each is, and what shows that it is needed
Each is a variant of `Rule` in `src/world.rs`, and can be left out. "Search": whether some hundreds of random plays find that it is; "seldom": one such run did, another did not.

| rule | variant | story | search |
|---|---|---|---|
| 1, line | `Line`, `Before` | `one_rival_is_one_fork` | yes |
| 1, levels | `Level` | `a_write_succession_asks_nothing_of_what_the_admin_key_signed` | no: 2 |
| 2, its own word | `Mine` | `who_handed_a_thing_over_and_then_changes_keys_opens_no_fork`, `an_honest_leave_asks_nobody`, `a_deputized_actor_speaks_for_whom_it_let_in` | yes |
| 2, also over an answer | | `a_vouch_overrides_an_answer` | |
| 2, a vouch | `Against` | `a_vouch_says_nothing_of_what_its_writer_had_not_heard_of` | seldom |
| 2, a list | `Immune` | `who_was_put_out_takes_nothing_back_by_a_date`, `a_date_takes_back_nothing_that_a_lowering_names` | yes |
| 3, shown | `Shown` | | yes |
| 3, an answer ends | `Answer` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` | yes |
| 3, the actor's alone | `Alone` | `who_was_away_ends_nothing` | seldom: 1 |
| 3, takes the role | `Rests` | `who_has_left_ends_nothing` | no: 1 |
| 5 | `Known` | `letting_an_actor_in_anew_ends_made_up_leaves`, `rival_keys_made_since_ask_nobody` | yes |
| 6 | `Last` | `a_side_that_cannot_hold_is_offered_to_nobody` | seldom |
| 7, when it begins | `Began` | `what_comes_first_to_who_is_new_says_nothing`, `a_rival_end_shown_first_shuts_nobody_out` | yes |
| 7, what it keeps | `Side` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` | yes |
| 6, each act | `Apart` | `a_side_that_others_are_on_can_be_chosen` | yes |
| 6, by one's own role | `Newcomer` | `a_founder_long_gone_asks_nobody_anything` | seldom |
| 8, in time | `InTime` | `nobody_speaks_for_what_came_after_the_date_of_the_change` | yes |
| 8, by its own order | `Order` | `a_clock_set_back_undoes_nothing` | once in 3000 |
| 8, its writer is in | `Inner` | `what_somebody_in_wrote_is_named_whenever_it_comes` | yes |
| 8, against | `Had` | `who_was_away_ends_nothing` | no: 1 |
| nothing named ahead counts, but a text | `Wait` | `nothing_named_ahead_counts_but_a_text` | seldom |
| snapshots | `Guard` | `a_snapshot_takes_in_nothing_late` | yes |
| history | | `a_deputized_grant_dated_back_gives_no_history`, `who_was_put_out_and_let_in_without_history_has_none`, `nobody_without_history_is_told_earlier_keys` | not in it |
| 9, 11 | `Sound` | `nobody_seals_to_a_key_that_is_due_itself`, `two_things_with_roles_on_each_other_come_to_rest` | yes |
| 10, all at once | `Whole` | `one_act_changes_each_actors_keys_once` | no |
| 11, to the keys granted to | `ToKeys` | `who_is_not_behind_an_actor_seals_to_whoever_was_first_and_to_rivals_together` | no |
| 11, together | `Together` | `who_is_not_behind_an_actor_seals_to_whoever_was_first_and_to_rivals_together` | no |
| 11, after a pass | `Answered` | `who_writes_at_the_same_moment_comes_to_rest` | with `TOGETHER`, in plays that take minutes |
| 12 | `Left` | `who_is_in_question_has_nobody_change_keys_for_ever`, `two_sides_of_one_actor_rest_and_who_is_out_on_both_opens_nothing` | no |
| 10, which end stays | `Stay` | `who_writes_at_the_same_moment_comes_to_rest` | no |
| 10, a join | | `a_made_up_rival_changes_no_keys` | |
| 13 | `Aside` | `each_side_replaces_by_its_own_reading` | no |
| the same | `Lasts` | `an_end_is_another_sides_only_while_there_is_one` | no |
| 9, who made it | `Upheld` | `an_end_outlives_the_keys_of_who_made_it` | once in 1000 |
| 14 | `Replace` | `each_side_replaces_by_its_own_reading` | yes |
| the same | `Kept` | `nobody_keeps_new_keys_to_herself` | yes, with liars |
| the same | `Hands` | `crossed_revokes_leave_nobody_in_without_a_key` | no |
| a thing read by itself | `Deep` | | yes |
| pre-fork keys | `Under`, `Tell` | `a_made_up_fork_hides_no_text`, `who_is_on_one_side_reads_the_same` | not in it |
| deputize | `Deputy` | `a_deputized_grant_has_two_ceilings`, `a_link_raises_and_goes_on_until_an_admin_ends_it` | grants are in it, left out never |
| blind stores | | `a_blind_store_serves_every_side_until_one_is_chosen` | asked at the end of each play |
| a key of each end held | `Each` | `who_signs_with_a_key_of_each_end_counts_at_all` | seldom |

Why the search does not find some:
1. What is lost comes back by the vouch of who had it in time, and where nobody in had it, it is lost by the rules too. So no assertion tells the two apart at rest.
2. It adds forks that are shown, and takes nothing unshown.

What the plays ask for these rules: nobody is asked about what somebody behind the author, who is here, knows (`check_spoken`), or about what a grant gave nothing to (`check_known`); who starts anew reads the same in whatever order it comes, can come to what each member reads, and is served by a store (`check_anew`). Passed over: what an honest word let in unheard, or by a clock that is wrong (`Game::known`).

The random plays say little of keys beside a fork: the stories carry that. A play that does not finish is slow until it is known to rest, as one that does not was first passed over for slow.

## How the rules were read
- "Before" and "after" a succession: by when the node came to go by it on T.
- A complete pass is as somebody says it is: who first meets a hostile peer begins on what that one shows, as with any revoke that is kept back.
- A commit signed with a rival end that the node does not go by is left out, and asks nothing by itself. Who is behind the actor goes by every end of somebody in, and several of these are no fork to it.
- The role a vouch takes to be named is that of the key it is signed with. F's own leave F names, and ends, with any role, by its admin key.
- A succession waits for the lowerings that made it due. A key that only somebody out went on from is not good: to everybody else it is no end.
- An answer ends no more than the key that signs it would sign. So F, lowered to write, answers for content by its key for write, and what it says of content does not stand by ending the grant of who lowered it.
- Which successions a node passes over behind an actor is a side of its own, kept with the actor: a thing read by itself from what was kept reads as all things read together (asked after every step). Worked out from nothing it may come out otherwise where things have roles on each other and there is a fork (`FRESH=1 KINDS=t SEED=389`), so it has to outlast a restart.
- T is pending only while somebody's role hangs on what is open. Two leaves of F's, of which one is spoken for, leave nothing to ask.
- A role by a grant to keys that the node does not go by is none: so who is behind F may have less on T than F has.

## Faults found
- **What an honest list or vouch let in before its writer had heard**: issues/let-in-by-who-had-not-heard.md. The stories state today's outcome, and the search passes over it (`Game::known`).
- **Two leaves of an admin that cross are a fork**, as two lists are: each names what its writer knew. F is out by either, and who comes new may be asked which, for good where nobody puts F out as well.
- **An answer falls with what puts its actor out** (`an_answer_falls_with_what_puts_its_actor_out`): issues/attack-on-the-rules.md, What is left. Nothing can be done about it.
- **What the rules on keys leave**: issues/keys-between-nested-actors.md. First of all, who was put out can still act as the actor by a join of old keys. Stories: `tests/attack_keys2.rs`.
- **Seen in the search and left**: an end that the other side of a fork replaced, and that a node was never given, which it goes by beside its own (`SEED=846`): nothing is sealed to it alone, so it opens nothing. `KINDS=u SEED=1003` is a fault of a check, and `SEED=20864` one of the model: issues/keys-between-nested-actors.md, 5 and Looked into. And somebody without the key for admin, as a liar's rival has it in question whether H was raised to that (`SEED=20144`): the price of 12.
- **What an independent attack found** on all but the keys of nested actors: issues/attack-on-the-rules.md. `tests/attack.rs` has its stories.
- **What a second one found** in the rules as they are here, and what of it is open, and what the plays pass over: the same issue; `tests/attack2.rs`.

## What a spec writer has to know besides
As the model has it:
- **The word** (2) is a vouch by F. What names role commits waits until these are held, and has not come until then. New keys count without it: what they ask about is open meanwhile. An older word goes once one by later keys names all that it did, as the new succession asks about the old word too.
- **What is remembered** of a thing that is let go of: F's role commits that counted at that node, by its own side, when F last had a role. What was open did not count.
- **Together** (7) is one batch, and all that came before the side began. No time of day is asked.
- **Before a complete pass** nothing is chosen, by default or by the user.
- **A grant** (5) names every succession on the way to each end that its writer goes by, and is to any of these ends. It names whole ends and no level, which is a fault: issues/attack-on-the-rules.md, Open, 6.
- **What no side can hold** (6): a taking that loses its own ground when it strikes beside what surely stands; and one that falls read as standing and read as fallen. Of a loop, what a node trusted stays as far as it defends itself: the most of it that stands where all strike but what this, and what surely stands, takes down.
- **May have, and hangs on** (6): the most is what an actor has with each open grant counting and no open lowering; the least the other way. Somebody's role hangs on what is open where the two differ for any actor.
- **Open and not asked**: does not count at that node.
- **The role that a word and an end take**: admin for a grant, a lowering and a purge request; write for content; for a vouch and a seal, that of the key that signed it. F ends its own leave with any role, by its key for admin. A grant by a deputized actor: F's own word at the level that signed it, anybody else's as admin.
- **Who wrote c is in** (8): each step of the path has the role of the level that signed on the thing behind the step before, and signed by a key of that level that is still one of an end gone by; of a fork of A, by the node's own side.

**Left to ask**, as the model does not say:
1. The road of the word (issues/attack-on-the-rules.md).
2. Whether what is remembered is shared among who is behind F, and what holds after a restored backup.
3. Whether a side begins anew for who was put out and comes back, and for a node that let go of T. In the model it never does, so what who is new is asked about, they leave out.
4. Of which sources a complete pass is, and what is shown before it.
5. How long what a user said is kept beside the side that came of it.
6. What a store does with what is open beyond whom it serves: stamps, drops.

## Not modelled
A road for a word by who has no role (above), and a pass that a hostile peer calls complete. The optimization for the mint admin alone: it takes more than one rule (issues/design-pass.md). Path keys (they count as the key that signed them), who rotates data keys and when, `purge_on_replace` but for the guard, the bytes of anything.
