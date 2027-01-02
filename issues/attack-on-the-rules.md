# What two attacks on the rules of counting left open
> Summary: The twelve rules of core/test/actor-model/README.md can be written as a spec once some of them are changed. An admin's node closes an actor on a leave that old keys made up, for good and unshown; a rival of an actor's keys puts in question all that a founder did; an actor's own word is lost with a node's memory and tells outsiders that it left. Also what was known before, what the checks pass over, and what a spec writer would have to ask.
> Priority: critical
> Tags: perm, security, spec, tess-call

F is an actor, A the thing behind it, T a thing. Mallory was behind F and is put out: she has its old keys. Each story named is in core/test/actor-model, `tests/attack2.rs` unless another file is given. It says what should hold, and asserts what comes out today. **Run** = in the model; **argued** = not. Keys between nested actors: issues/keys-between-nested-actors.md.

## Faults of structure
**1. An admin's node makes a made-up leave its own** (rules 12 and 3; run, `closing_makes_a_made_up_leave_an_admins_own`).
1. F may let others in to T. Mallory is put out, and F's keys change.
2. An admin of T has not heard. Mallory shows them two acts by the old keys: F lets Dan in, and leaves.
3. The admin's node closes F, unasked, with a list of what it has of F. That names Dan's grant, and a list stands against every succession that it does not name.

F is out and Dan is in, for everybody, for good, and no fork shows it. It takes Mallory one admin whom she reaches before the new keys do. An admin ends it, if they notice. It makes the first case of issues/let-in-by-who-had-not-heard.md, which needed somebody to lower F, a thing she brings about at will.

**2. The same with honest people alone** (run, `closing_puts_out_who_was_let_in_again`). Wim leaves, and an admin lets him in anew. Another admin hears of the leave first, and her node closes him by a later date. He is out for everybody, nobody decided that, and nothing shows it. Only letting him in once more ends it.

**3. A rival of F's keys puts in question all that F did on T** (rules 1, 3 and 6; run, `a_rival_of_keys_puts_in_question_all_that_a_founder_did`). F's word is against what its keys came of, so against no rival. Mallory makes one from the first keys, by any date, also years later and after F has spoken. To whoever has no side, each act that F signed by the first keys is then open again.
- **Everybody whom F ever put out of T is served by blind stores again**, and may stamp there if they could write (argued). No side would serve them. They get no keys.
- **Everybody new is asked**, also where F has left T.
- **Nobody can end it where F minted T**, or let in all of its admins: these have no ground without F's act, so an admin's grant that says which keys are F's is in question too. Where an admin has a ground of their own, putting F out and letting it in anew ends it.
- It is shown, as a fork of F's keys. That such a fork cannot be ended for everybody was known (notes/actors.md, What no rule can give). New is that it reaches what was settled before it, and things that F has left.

**4. What F knows is in the memory of its nodes, and nowhere else** (rules 2, 10 and 11). In each case who comes new is asked what was settled, or what somebody could settle; where F has left, stores serve it again; and where F minted T no admin can end it.
- **The node that remembered is gone** (run, `a_handed_over_thing_is_asked_about_where_the_word_is_kept_back_or_forgotten`). F handed T over and has spoken once. Its keys change again, and nobody is left who had T. Those behind F hold its first word and may not repeat it. So a word lasts as long as a node that had the thing. Keys change mostly because a node is lost, so the memory goes just when it is needed.
- **New keys without the word** (same story). Who brings T's people F's succession may keep the word back. Mallory can, for as long as T's people do not meet F's. Nothing in the succession says that a word belongs to it.
- **What a user says is not written** (run, `what_a_user_behind_the_actor_says_is_told_to_nobody`). Ann's phone alone had T and is lost. Ben, behind F, comes to T after the change, is asked, and says that all stands. That stays at his node, as no rule has it written: each who comes new is asked the same.

**5. F's key unit tells who once had T whether F left it** (the road for a word; run as to what is named, argued as to the road: `a_key_unit_tells_who_had_a_thing_whether_its_actor_left`). Words on things where F has no role go in its key unit, as IDs; those on things where it has one go on the thing. Anybody who knows F can sync the unit for ever.
- Who was put out of T and kept the IDs of its role commits sees at each change of F's keys whether F still has a role there. vision/permissions.md promises that syncing an actor gives no way to enumerate the things it has roles on, and spec/sync-judgement.md §2 that nothing in a key unit says what it has a role on.
- Everybody else sees how many role commits F made on things it has left, and how many more at each change.
- That two things share F tells nothing new: who can match an ID holds the commit, which names F.
- **Cost**: every change names all of them again, and no rule lets an older word go. For 300 things left, 3 role commits on each and 50 changes of keys that is 45,000 IDs, 1.4 MB, at each node that holds anything naming F.

**Common causes**
- **What a node writes unasked stands by its writer's own role, not by what it was written on.** A closing outlives the leave (1, 2), a vouch outlives its author's being in (issues/let-in-by-who-had-not-heard.md, second case).
- **What settles a question is not in the commits**: it is remembered, kept back or said to one node alone (4). To put it where outsiders find it shows what an actor should not show (5).
- **Whose a commit is cannot be settled while whose the keys are is not** (3). Rule 2 promises "everywhere", and it holds on one line of keys.

## Faults of wording
**6. What is asked.**
- **A question for each act and each succession, not for each act** (run, `what_is_answered_for_one_succession_at_a_time_is_asked_for_ever`). Two honest people replace F's keys at once. Who comes new says that a leave of F's stands, against the one and then the other, and is asked the same for ever. Said once of the act, it settles.
- **A choice that settles nothing is offered**: where four lowerings put each other out, one that stands on either side is among the choices, and picking it changes nothing. Found with honest people alone: `search.rs`, `KINDS=r`, `SEED=110`, asked as actor 4. The random plays give up after 30 answers and say nothing. Picking two that put each other out, in one answer, gives a reading in which both are out, which no node comes to by itself.
- **Which end is F's comes first**: that answer settles every act, yet each act is listed beside it (3).
- **As many questions as Mallory signs** (run, `who_brings_an_actors_new_keys_asks_an_admin_as_much_as_they_like`). She brings an admin F's new keys together with any number of acts by the old ones. They came together, so each is open, and the admin may do nothing on T until all are answered or F's answer comes.

**7. A date that somebody else pushed ahead** (rule 10; run, `a_date_ahead_makes_what_old_keys_sign_since_in_time`). What is written on A is dated after all that is there. Before she is put out Mallory writes there by a date ahead, and F's new keys are dated after that. What she then signs by the old ones, and shows an admin before the new keys come, is in time by that date, and the admin's node vouches for it: for everybody, unshown. Both clocks are right. By spec/crdt.md §2.2 a date may be `MAX_DRIFT` ahead, so she has an hour (argued).

**8. A grant names keys without their level** (rule 6; run, `a_rival_for_write_hides_a_grant_to_who_holds_the_admin_key`). Mallory only wrote behind F. By the old key for write she makes a rival, which an admin of T hears first. A grant by who goes by the honest one gives F nothing there, though what F does by its admin key, the same in both, counts. Shown; ended by an admin of F's who replaces all its keys.

## What is left of the first attack
1. **An answer falls with what it should end** (`tests/attack.rs`, `an_answer_falls_with_what_puts_its_actor_out`). By F's old keys Mallory makes Dan an admin, and he puts F out, naming that, dated before the keys changed. The answer rests on F's role, so the two are a fork, and who comes new is asked though F answered. An admin whom Dan did not put out ends it by putting both out and letting F in anew. Where he puts out every admin, nobody does. No rule can tell it from F put out honestly (notes/convergence-design.md, What cannot all hold).
2. **A complete pass is as the peer says.** Who starts with a hostile peer begins on what that one shows, and the rest then comes late. An admin's grant that names the actor's keys bounds it.
3. **An admin who has heard only of a rival's keys lets in the rival**, for everybody (`tests/attack.rs`, `who_is_let_in_by_a_rivals_keys_is_who_holds_these`). Shown once the honest keys come, and ended by one act of an admin.
4. **Joiners by a link**: a deputized grant gives no history, so who comes in by a link has none of their own. They hold the link's key, which may open what the link was given (argued). Another rule that passes the same stories: where no admin has granted the actor anything since it last had no role, a deputized grant decides.

## Two wishes that clash at a list
They do clash (argued). Olga lowers F, naming its grant of Dan, and a succession comes that she had not heard of, dated before. Whether Mallory holds F and dates the succession back, or held its old keys and made the grant up, the commits are the same. F's word does not tell the cases apart: whoever holds the new keys gives it or withholds it. That somebody on T heard of the succession first does not either, as a peer picks the order. So no third reading satisfies both.

But that it is **unshown** is not forced. A node that holds the list and F's word sees that F did not name what the list kept, and can say so to the admins. It costs no rule, and a false alarm takes nothing.

## What held
- **Nodes with the same commits never read otherwise unshown**: 1500 plays of scenes with two who lie, and 500 each of three kinds with each of three excuses of the checks narrowed.
- **The order of answers changes no role**, where each act is answered alike whichever succession asks: 130 plays of scenes. What nobody's role hangs on is left unasked, and may end otherwise.
- **Two who close at once** read alike (`two_who_close_at_once_come_to_read_alike`).
- **Two admins who name different ends** are a fork that either ends for who is new, by one act (`two_admins_who_name_different_ends_are_a_fork_that_one_ends`). Who had a side keeps it until their user picks.
- **Two honest ends at once**: a grant that names one gives F nothing where the other is gone by, which is shown, until the two are joined.

## What the plays pass over
The excuses in `src/check.rs` that were narrowed hid nothing (`known` only where somebody honest names it; a fork of roles only where it touches the act; a date that differs only where a clock does). What hides the faults above is what no play does, or no check asks:
- nobody comes to be behind F who never had T, and no node forgets;
- nobody who lies dates anything ahead of now;
- F is hardly ever let in with the right to let others in, then made to leave before an admin who has not heard;
- words come with all else, and never by a road of their own;
- no check asks whom a store serves that no side would, or whether somebody honest was put out by what no person decided;
- `check_anew` stops after 30 answers and reports nothing; `check_spoken` skips an actor whose keys are forked; `check_ended` skips where a leave is in question; `check_left` skips where anything is.

## Are twelve rules the least?
Argued. Nine would say the same, and eight would do:
- **3 is the second half of 2**, and **9 is how 7 is worked out**.
- **10 and 11 are one**: a node speaks, for or against, only of what it had before. No play tells what 11 adds, only a story.
- **12 is the one to drop**, or to change. It is an act, not a rule of counting, and does harm (1, 2). It is there because a leave by who was no admin takes nothing that they gave. Without it, whoever left and might let others in, by a used link too, can let people in by an old date until an admin puts them out. That is one person at a time, seen among the grants. Or a closing stands only while the leave it names does, and takes no grant made since.

Not to drop: the word of a list against a succession (rule 3), or who was put out takes back all that they gave; that an admin's grant says which keys are F's (rule 6), or no fork of them ever ends on T; that one's own role decides (rule 9), or each who comes new is asked about a founder long gone.

## What a spec writer would have to ask
Nobody could write it from README.md alone.
1. **The word**: what kind of thing it is; where it goes; who takes it, before they hold what it names too; whether new keys count without it; when an older one may go.
2. **The memory**: what "counted then" is where an act was in question; whether A's nodes share it; what after a restored backup.
3. **When a side begins anew**: for who was put out and comes back, and for a node that let go of T and knows F's keys by another thing. In the model it never does, so they leave out what who is new is asked about.
4. **Together**: the same batch, pass or millisecond.
5. **A complete pass**: of which sources, and what is read, shown and written before it.
6. **A grant to keys**: whether it names the ends or all before them; of which levels, those for read among them; what where it names two rivals.
7. **What no side can hold**, and which takings of a loop trust keeps: only in code, core/test/roles-model/src/case.rs.
8. **Hangs on it**: how the least and the most role are worked out.
9. **What is asked**: the unit, the order, what an answer does in a loop, whether it is written, how long it lasts.
10. **What is open and not asked**: that it does not count, and what a store makes of it.
11. **Which role a word and an end take** for each kind of commit, a leave and a vouch among them: only in `World::need`.
12. **Who wrote c is in**: at which level, and where A is itself forked.
13. **Who might let others in** (rule 12): an admin that left too; by which date; what where the leave is in question.

## For Tess
1. May an actor that is out still say which commits were its own? If so, by which road, as its key unit shows that it left (5)?
2. Somebody once behind an account can for good have everybody new to what it minted asked whose the keys are, and have stores serve those it put out (3). Is it enough that this is shown?
3. Should nodes close who left, unasked (1, 2)?
4. Is it enough that 1 under What is left ends by an admin's act, and not at all where every admin was put out?
