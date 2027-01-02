# actor-model
> Summary: The model of issues/design-pass.md, which its spec will be written from: where each rule is, what shows that it is needed, how the rules were read, the faults found, what is not in it.

In it: whose a commit is, and whether its author might make it; levels of keys; several things, and actors behind each other; data keys as far as forks touch them; deputize and links; whom a blind store serves; people long apart or away, some gone for good, whose clocks differ; two who lie. The random plays have no data keys, and of history and links only what stories show.

- `src/world.rs`: commits, successions, names, lines of keys. `src/read.rs`: a reading, from the commits held and the node's sides alone. `src/node.rs`: the sides a node comes to, and what it shows. `src/writer.rs`: what an honest node writes. `src/data.rs`: data keys beside a fork, and blind stores. `src/check.rs`: what is asserted after every step, and at rest.
- `tests/stories.rs`: each rule beside its absence. `tests/search.rs`: random plays, of two sorts: any acts in any order, and scenes that put together what the rules are about. `tests/attack_keys.rs`: an attack on the keys of nested actors, its stories stating what is still wrong, and plays that a reckoning of their own judges (`plays`: `RUNS`, `FROM`, `LIES`; `play`: `SEED`).
- By hand: `cargo test -p actor-model --test search -- --ignored --exact large --nocapture` (`RUNS`, `FROM`, `KINDS`), `controls` (`ONLY`: one rule), `one` and `nodes` (`SEED`).
- What strikes and upholds what is settled by roles-model's `Case`, with sides asked last. A need that is surely met leaves nothing to ask about what else would meet it.

## Reasons first, sides last
**What no side can hold falls for everybody, whatever else is open. What is left open are the forks, the same at every node with the same commits. A node's sides answer these, and nothing else.** So outside a fork a reading depends on the commits alone. `check_reasons` holds every node to it after every step. Today's order, trust first, fails: issues/a-chosen-side-outside-the-open-reading.md.

What a node has left out stays out, also while some other fork below it is open.

## The rules
Provisional until Tess has seen them. F is an actor with a thing A behind it, T a thing, c a commit by F on T. Two questions are asked of c, each by itself: a word about the one says nothing of the other.

**Whose is it?** About keys.
1. **A succession asks.** Each one on the line of the ends gone by that replaced the key that signed c asks whether c is F's. Nothing else does.
2. **A word settles that for c, everywhere.** F's own, signed with its new keys at the level that c was signed at, takes no role. Anybody else's takes the role on T that c takes.
3. **A word says what it is against.** F's: what its keys came of. A vouch: what it lists. A lowering's list: every succession of whom it lowers that it does not name.
4. **Without a word it is a fork**, which F may end against c: its answer ends what nobody speaks for. To end is to take, so that needs the role.

**Might F make it?** About roles.

5. **By a grant that stands and no lowering since**, unless that lowering's list, or a vouch by who has the role, names c.
6. **A grant is to the keys that its writer went by, and to what comes of them.** To others of F's, older or a rival's, it gives nothing, but by a word. Where somebody has no side of a fork of F's keys, an admin's grant that stands says which are F's on T.

**What a node makes of it**

7. **Reasons first, sides last.** What no side can hold falls for everybody. A side answers what is left open, and nothing else.
8. **A side begins with a role on T**, after a complete pass of T and of the keys of the actors on it. What came before that came together. From then on, what was had before a succession is kept, and what comes after it is left out.
9. **Each act is asked by itself.** What may stand is worked out with all that is open read for it. Who has a role only if an act stands, or only if it falls, goes by that. Their user is asked for the rest, while somebody's role hangs on it. A store that has chosen nothing serves whoever may have a role.

**What a node writes unasked**

10. **It says what it knows.** It had c before the succession, by its own order and by the succession's date (who made that one: by its own order alone). Or it is behind F, and who wrote c is in.
11. **It ends only what it was there for**: who had T before the succession.
12. **An admin closes who left** and might let others in: by a lowering, with its list.

**History** comes by an admin's grant alone, since the actor last had no role. Data keys are told to who has it; to others, those made since they were let in.

### An actor that has no role there
What rules 2 and 10 ask of who is behind F, once F has left T or was put out:
- **Who remembers what**: its node lets go of T as today, and keeps the IDs of the role commits that F signed there and that counted then, F's leave among them. Not content: whoever writes T speaks for that. 32 bytes each, for few commits. It says each again at every change of F's keys, so as long as F lives. Who never had T, or lost that device, knows nothing. To keep the IDs in A, for all behind F, would mend that (not tried).
- **How the word gets there**: in F's key unit, beside the succession that asks. Every node of T syncs that unit anyway, or it would not have heard of the succession. The word is the IDs alone, and names no thing. A node takes it for what it holds. So there is no road onto T for who has no role there, and what such a word can fill is the unit that F's people can fill already.
- **To settle when it is specified**: nobody who has let go of T can wait for what a word names, as rule "nothing named ahead" has it (`Wait`). So whoever repeats a word of somebody else behind F repeats only the IDs that they remember. In the model the word is a commit on T, and the node that wrote it uses what it remembers.

### What such a word gives to who was put out
Nothing that they lack. Who holds F's new keys can sign the same act anew, by any date, and no succession asks about that. Both then need a grant to F before that date and no lowering since, or a list that names them, and a word is no list (`a_word_makes_no_role`). Who holds the old keys alone cannot write one. What is new: commits by old keys that somebody honest listed or vouched for unheard can be made F's by one who is in. The list did that already.

### What a user is shown, and picks
For a fork of commits (F, S): each act that S asks about, with what it does ("made Dan an admin"), and whether it is kept, left out or open. They say of any of these, one or all, whether it stands. What follows from that is settled, and they are asked for the rest. For a fork of keys: which end; for two who put each other out: which of the two.

### What each costs
- **Words without a role**: the memory above, and that a hostile twin cannot be told: where old keys made up the hand-over, F is silent, and the fork stays (`nobody_speaks_for_a_made_up_hand_over`).
- **Grants to keys**: what somebody behind F wrote by old keys, not having heard of the new ones, needs a word if F was let in anew meanwhile; before, it counted where it was had in time. And an admin who has heard only of a rival's keys lets in the rival, for everybody, until they see the fork and let F in anew (`who_is_let_in_by_a_rivals_keys_is_who_holds_these`). In return an admin can end a fork of F's keys on T, which nobody could.
- **Each act by itself**: who comes new has to say more, where nobody is left to speak: what their own role does not rest on was decided with it before (`a_new_node_of_an_old_member_is_asked_or_reads_as_she_does`). What may stand is wider than what some side gives: a store may serve somebody whom each side has put out by an act of its own, while the fork lasts (spec/validity.md §5.3 says the same).
- **Clocks**: rule 10 asks a clock of everybody but who made the change. One that is behind at who received c, or ahead at who changed the keys, lets in what old keys made up in between; the other way round, one who had c in time keeps silent.

### Kept, though tried without
- **A list speaks against what it does not name** (`Immune`). Words without a role do away with its first reason, that a lowered F cannot speak. The second stays. Two wishes clash, over the same commits: Olga lowers F, and names F's grant of Dan. A succession of F's comes that she had not heard of, dated before that.
  - It was made late by who was put out, to take back what F did. Then the grant should stand, and F's texts too (`who_was_put_out_takes_nothing_back_by_a_date`).
  - It is honest, and old keys made up the grant. Then it should fall (`a_list_lets_in_for_good_what_old_keys_made_up`).

  The rule takes the first: who was let in is seen among the grants, and an admin can put them out, while nobody could give back the texts.
- **`Alone`, `Had`, `Rests`** are the three parts of what "F ends" means: only F, only who was there, only with the role. Each has a story without which it ends something honest.

Gone: that a vouch overrides an answer (`Over`), which follows from 2 and 4, and that an answer repeats the one before it (`Chain`), which saved bytes alone.

## Where each is, and what shows that it is needed
Each is a variant of `Rule` in `src/world.rs`, and can be left out. "Search": whether some hundreds of random plays find that it is; "seldom": one such run did, another did not.

| rule | variant | story | search |
|---|---|---|---|
| 1, line | `Line`, `Before` | `one_rival_is_one_fork` | yes |
| 1, levels | `Level` | `a_write_succession_asks_nothing_of_what_the_admin_key_signed` | no: 2 |
| 2, its own word | `Mine` | `who_handed_a_thing_over_and_then_changes_keys_opens_no_fork`, `an_honest_leave_asks_nobody`, `a_deputized_actor_speaks_for_whom_it_let_in` | yes |
| 2, also over an answer | | `a_vouch_overrides_an_answer` | |
| 3, a vouch | `Against` | `a_vouch_says_nothing_of_what_its_writer_had_not_heard_of` | seldom |
| 3, a list | `Immune` | `who_was_put_out_takes_nothing_back_by_a_date`, `a_date_takes_back_nothing_that_a_lowering_names` | yes |
| 4, shown | `Shown` | | yes |
| 4, an answer ends | `Answer` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` | yes |
| 4, the actor's alone | `Alone` | `who_was_away_ends_nothing` | seldom: 1 |
| 4, takes the role | `Rests` | `who_has_left_ends_nothing` | no: 1 |
| 6 | `Known` | `letting_an_actor_in_anew_ends_made_up_leaves`, `rival_keys_made_since_ask_nobody` | yes |
| 7 | `Last` | `a_side_that_cannot_hold_is_offered_to_nobody` | seldom |
| 8, when it begins | `Began` | `what_comes_first_to_who_is_new_says_nothing`, `a_rival_end_shown_first_shuts_nobody_out` | yes |
| 8, what it keeps | `Side` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` | yes |
| 9, each act | `Apart` | `a_side_that_others_are_on_can_be_chosen` | yes |
| 9, by one's own role | `Newcomer` | `a_founder_long_gone_asks_nobody_anything` | seldom |
| 10, in time | `InTime` | `nobody_speaks_for_what_came_after_the_date_of_the_change` | yes |
| 10, by its own order | `Order` | `a_clock_set_back_undoes_nothing` | once in 3000 |
| 10, its writer is in | `Inner` | `what_somebody_in_wrote_is_named_whenever_it_comes` | yes |
| 11 | `Had` | `who_was_away_ends_nothing` | no: 1 |
| 12 | `Close` | `who_has_left_lets_nobody_in` | yes |
| nothing named ahead counts, but a text | `Wait` | `nothing_named_ahead_counts_but_a_text` | seldom |
| snapshots | `Guard` | `a_snapshot_takes_in_nothing_late` | yes |
| history | | `a_deputized_grant_dated_back_gives_no_history`, `who_was_put_out_and_let_in_without_history_has_none`, `nobody_without_history_is_told_earlier_keys` | not in it |
| honest ends beside a fork | `Aside`, `Replace` | `each_side_replaces_by_its_own_reading` | `Replace` |
| the same | `Lasts` | `an_end_is_another_sides_only_while_there_is_one` | seldom |
| the same | `Pending` | `who_has_no_side_seals_nothing` | no: below |
| the same | `Hands` | `crossed_revokes_leave_nobody_in_without_a_key` | no: below |
| two sides, one actor | `Theirs`, `Only` | `two_sides_behind_one_actor_come_to_rest`, `a_rival_end_of_nobodys_side_opens_nothing` | no: below |
| nested actors | `Sound` | `nobody_seals_to_a_key_that_is_due_itself`, `two_things_with_roles_on_each_other_come_to_rest` | yes |
| a thing read by itself | `Deep` | | yes |
| pre-fork keys | `Under`, `Tell` | `a_made_up_fork_hides_no_text`, `who_is_on_one_side_reads_the_same` | not in it |
| deputize | `Deputy` | `a_deputized_grant_has_two_ceilings`, `a_link_raises_and_goes_on_until_an_admin_ends_it` | grants are in it, left out never |
| blind stores | | `a_blind_store_serves_every_side_until_one_is_chosen` | asked at the end of each play |
| a key of each end held | `Each` | `who_signs_with_a_key_of_each_end_counts_at_all` | seldom |

Why the search does not find some:
1. What is lost comes back by the vouch of who had it in time, and where nobody in had it, it is lost by the rules too. So no assertion tells the two apart at rest.
2. It adds forks that are shown, and takes nothing unshown.

What the plays ask for these rules: nobody is asked about what somebody behind the author, who is here, knows (`check_spoken`), or about what a grant gave nothing to (`check_known`); who left lets nobody in (`check_left`); who starts anew reads the same in whatever order it comes, can come to what each member reads, and is served by a store (`check_anew`). Passed over: what an honest word let in unheard, or by a clock that is wrong (`Game::known`).

Of the rules on keys beside a fork, `Pending`, `Hands`, `Theirs`, `Only` and `Aside` are shown by stories alone: 300 plays of scenes with nested actors (`KINDS=t`) find nothing with any one left out. So the search says little of these together. Plays that take minutes are slow for their many commits, and mostly rest (`KINDS=t`, `SEED` 26, 111, 195, 468, 475 and 798 all do); but one such of `tests/attack_keys.rs` never does, so a play that does not finish is not to be passed over.

## How the rules were read
- "Before" and "after" a succession: by when the node came to go by it on T.
- A complete pass is as somebody says it is: who first meets a hostile peer begins on what that one shows, as with any revoke that is kept back.
- A commit signed with a rival end that the node does not go by is left out, and asks nothing by itself. Who is behind the actor goes by every end of somebody in, and several of these are no fork to it.
- The role a vouch takes to be named is that of the key it is signed with. F's own leave F names, and ends, with any role, by its admin key.
- A succession waits for the lowerings that made it due.
- An end is another side's where who made it knew of the lowering by which they, or somebody it is sealed to, are out here; and only while that lowering is in a fork.
- An answer ends no more than the key that signs it would sign. So F, lowered to write, answers for content by its key for write, and what it says of content does not stand by ending the grant of who lowered it.
- Who replaces keys goes on from the last end made by somebody in. Where there is no other, one made by who is out is gone by until then.
- A key is due where it is sealed to a key that is no end. Of another actor's rival ends, only who is behind that actor, or has chosen, tells one from another: else one with a role there who goes by one and one who goes by the other replace for ever.
- A seed goes to no key that is due itself, or whose own seed is sealed to one that is, and so on; level by level. This alone brings two things with roles on each other to rest, without the rule of spec/actors.md §7, Left out, that no key may lead back to what it replaces.
- An end that only somebody out went on from is due itself: to everybody else it is no end.
- Who is not behind H does not add a seal to H that whoever gave the keys left out, unless H was let in since: they cannot tell why it was left out.
- Who made the keys of an end and is out seals them to those who are in.
- A seal to another side's end of some actor makes nothing due, as long as everybody whom that end is open to is in on some side: provisional, issues/keys-between-nested-actors.md.
- Which successions a node passes over behind an actor is a side of its own, kept with the actor: a thing read by itself from what was kept reads as all things read together (asked after every step). Worked out from nothing it may come out otherwise where things have roles on each other and there is a fork (`FRESH=1 KINDS=t SEED=389`), so it has to outlast a restart.
- T is pending only while somebody's role hangs on what is open. Two leaves of F's, of which one is spoken for, leave nothing to ask.
- A role by a grant to keys that the node does not go by is none: so who is behind F may have less on T than F has.

## Faults found
- **What an honest list or vouch let in before its writer had heard**: issues/let-in-by-who-had-not-heard.md. The stories state today's outcome, and the search passes over it (`Game::known`).
- **Two leaves of an admin that cross are a fork**, as two lists are: each names what its writer knew. F is out by either, and who comes new may be asked which, for good where nobody puts F out as well.
- **An answer falls with what puts its actor out** (`an_answer_falls_with_what_puts_its_actor_out`): issues/attack-on-the-rules.md, What is left. Nothing can be done about it.
- **Keys where another actor has a role behind one**: eight cases, among them one that never rests with honest people, and a leak by the provisional rule `Theirs`: issues/keys-between-nested-actors.md. Mends tried in a copy: notes/studies/nested-keys.md.
- **Shut out though everybody is there** (`KINDS=t`, `SEED=793`): both X and Y are forked, one of several ends of F is due to one side and only the other opens it, so F is sealed nothing of H's. It is the last case of issues/keys-between-nested-actors.md with a fork in place of a loss.
- **Nested actors with two who lie** (`KINDS=u`): an end that stays open (`SEED=5397`), a seal to who is out (5163) and keys replaced for ever (1635), about as often as before the rules were written anew. Untraced; of the kinds in issues/keys-between-nested-actors.md.
- **What an independent attack found** on all but the keys of nested actors: issues/attack-on-the-rules.md. `tests/attack.rs` has its stories.
- **What a second one found** in the rules as they are here, on rules 2, 3, 6, 9, 10 and 12, and what the plays pass over: the same issue; `tests/attack2.rs`.

## Not modelled
A road for a word by who has no role (above), and a pass that a hostile peer calls complete. The optimization for the mint admin alone: it takes more than one rule (issues/path-keys.md). Path keys (they count as the key that signed them), who rotates data keys and when, `purge_on_replace` but for the guard, the bytes of anything.
