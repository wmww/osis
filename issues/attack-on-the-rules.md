# What two attacks on the rules of counting left open
> Summary: The rules of core/test/actor-model/README.md wait for Tess. Open: a rival of an actor's keys puts in question all that a founder did; by which road an actor that has left says which commits were its own; what a user says is told to nobody; who left can let others in by an old date. Also what was known before, and what the checks pass over.
> Priority: critical
> Tags: perm, security, spec, tess-call

F is an actor, A the thing behind it, T a thing. Mallory was behind F and is put out: she has its old keys. Rules by the numbers of core/test/actor-model/README.md, The rules. Each story named is in its `tests/attack2.rs` unless another file is given. Keys between nested actors: issues/keys-between-nested-actors.md.

## Open
**1. A rival of F's keys puts in question all that F did on T** (rules 1, 2 and 5; `a_rival_of_keys_puts_in_question_all_that_a_founder_did`). F's word is against what its keys came of, so against no rival. Mallory makes one from the first keys, by any date, also years later and after F has spoken. To whoever has no side, each act that F signed by the first keys is then open again.
- **Everybody whom F ever put out of T is served by blind stores again**, and may stamp there if they could write (argued). No side would serve them. They get no keys.
- **Everybody new is asked**, also where F has left T: one question, which end is F's.
- **Nobody can end it where F minted T**, or let in all of its admins: these have no ground without F's act, so an admin's grant that says which keys are F's is in question too. Where an admin has a ground of their own, putting F out and letting it in anew ends it.
- It is shown. That such a fork cannot be ended for everybody was known (notes/impossible.md, Keys that have been replaced).

**2. What F knows is in the memory of its nodes, and nowhere else** (rules 2 and 8).
- **The node that remembered is gone, or the word is kept back** (`a_handed_over_thing_is_asked_about_where_the_word_is_kept_back_or_forgotten`). A word lasts as long as a node that had the thing. Keys change mostly because a node is lost, so the memory goes just when it is needed. Who brings T's people F's succession may keep the word back.
- **What a user says is not written** (`what_a_user_behind_the_actor_says_is_told_to_nobody`). Ben, behind F, comes to T after the change, is asked, and says that all stands. That stays at his node: each who comes new is asked the same.
- What follows is what the last of the choices below shows.

**3. Who left and might let others in still can**, by any date, until an admin puts them out (`tests/attack.rs`, `who_has_left_lets_others_in_until_an_admin_puts_them_out`): one person at a time, seen among the grants. So can whoever holds a used link's key. It is the price of having no node put anybody out unasked, which did worse (README.md, What is written unasked).

**4. As many questions as Mallory signs** (`who_brings_an_actors_new_keys_asks_an_admin_as_much_as_they_like`). She brings an admin F's new keys together with any number of acts by the old ones. They came together, so each is open, and the admin may do nothing on T until all are answered or F's answer comes.

**5. Answers of a second kind**: of several who put each other out, one answer settles one fork, and which questions come next hangs on it. Two who would say the same of everything may so be asked different things, and end with other roles (`tests/search.rs`, `orders`: `KINDS=s`, `FROM=73`). They have said different things, and each is shown the fork. Who gives the same answers reads the same.

**6. A grant names keys without their level** (rule 5; `a_rival_for_write_hides_a_grant_to_who_holds_the_admin_key`). Mallory only wrote behind F. By the old key for write she makes a rival, which an admin of T hears first. A grant by who goes by the honest one gives F nothing there, though what F does by its admin key, the same in both, counts. Shown; ended by an admin of F's who replaces all its keys.
- **Tried: each level's key by itself**, which mends this story. But then F has one role by its key for admin and another by that for write, and a node behind F has to ask for the role that its own key gives. With one role for F, somebody who only writes behind it found itself an admin's equal, and answered for ever (`KINDS=t`, `SEED=20145`). So it takes a role for each level wherever one is asked, which is more than a line.

## The road of an actor's own word (for Tess)
Rule 2 lets F say which commits were its own though it has left T, or was put out. The word has to reach T's people, who no longer talk to F's. On paper only; none is built or modelled.

| | In F's key unit, in the clear | There, sealed under T's last data key that F held, and padded | On T itself | No word from who is out |
|---|---|---|---|---|
| **What it is** | the IDs of F's commits on things it has left | the same, one sealed block for each such thing | a commit on T by F, naming commits that T holds | nothing |
| **Who carries it** | whoever syncs F's keys, as all of T's people do | the same | T's nodes take it from an actor without a role, as they hold what it names, and pass it on as any commit of T's | nobody |
| **What outsiders see** | how many role commits F made on things it has left, and how many more at each change of keys | that there are blocks; their number, if that is not padded too | nothing | nothing |
| **What somebody once on T sees** | at each change, whether F still has a role there | the same, if they held that data key: everybody who read T until F left did | nothing, once they are out | nothing |
| **What T's people see** | that F's keys changed, as now | the same; but who was let in without history, and blind stores, cannot open it: they go on asking, and serving F | the same, and that somebody of F's still speaks | the same |
| **What F's nodes remember** | the IDs, about 100 bytes for a thing | the IDs and the data key | the IDs, which thing it was, and how to reach somebody on it | nothing |
| **What it costs** | every change names all again, to everybody who knows F | the same, and the padding | one small commit on T for each change, if the two meet | nothing |
| **What honest people see when it fails** | the last column | the last column, and newcomers without history and stores always | the last column, until somebody of F's meets somebody of T's | as below |

**On T itself** needs two things: that a node of F's may hand over a word to a node of T's though it has no role there, and that it does so only where the other has shown that it holds T, so that nobody learns of T by it. T's nodes keep no more than one word for each commit of F's that is in question, so it cannot be used to fill T.

**With no word**, run in the model with the word of who has no role left out. F let Olga, an admin, and New in, and is out of T; then its keys change.

| | T minted by Olga, or she heard of F's leave before the keys | T minted by F, and Olga put F out or had heard of its leave | F left, and nobody on T heard before the keys changed |
|---|---|---|---|
| **Olga** | nothing | reads on; a mark for good | is asked: did F leave |
| **Somebody Olga let in, who starts anew** | nothing | reads at once, not asked; a mark for good | is asked |
| **Somebody F let in, who starts anew** | nothing | is asked, for good: is Olga in | is asked |
| **A blind store** | serves as before | serves F again, and whomever F had put out | the same |
| **What ends it** | | nothing: Olga has no ground but F's act | Olga, where she minted T: she answers, and puts F out |

(The first column is for T minted by Olga. Where F minted T, having heard of the leave in time is the second.) So it hurts where F minted T and handed it over, and there above all a new device of somebody whom F itself had let in.

**Which I would take**: on T itself. It is the only one that tells nobody anything that they did not know, its cost is on the thing that gains by it, and it reaches blind stores and who has no history. When it fails it is the last choice, which is bearable: a mark, and a question to some. If that road is thought too much for what it gives, no word at all before either of the first two: they tell people once on T, for ever, whether F is still there.

## What is left of the first attack
1. **An answer falls with what it should end** (`tests/attack.rs`, `an_answer_falls_with_what_puts_its_actor_out`). By F's old keys Mallory makes Dan an admin, and he puts F out, naming that, dated before the keys changed. The answer rests on F's role, so the two are a fork, and who comes new is asked though F answered. An admin whom Dan did not put out ends it by putting both out and letting F in anew. Where he puts out every admin, nobody does. No rule can tell it from F put out honestly (notes/impossible.md, Keys that have been replaced).
2. **A complete pass is as the peer says.** Who starts with a hostile peer begins on what that one shows, and the rest then comes late. An admin's grant that names the actor's keys bounds it.
3. **An admin who has heard only of a rival's keys lets in the rival**, for everybody (`tests/attack.rs`, `who_is_let_in_by_a_rivals_keys_is_who_holds_these`). Shown once the honest keys come, and ended by one act of an admin.
4. **Joiners by a link**: a deputized grant gives no history, so who comes in by a link has none of their own. They hold the link's key, which may open what the link was given (argued). Another rule that passes the same stories: where no admin has granted the actor anything since it last had no role, a deputized grant decides.

## Two wishes that clash at a list
They do clash (argued). Olga lowers F, naming its grant of Dan, and a succession comes that she had not heard of, dated before. Whether Mallory holds F and dates the succession back, or held its old keys and made the grant up, the commits are the same. F's word does not tell the cases apart: whoever holds the new keys gives it or withholds it. That somebody on T heard of the succession first does not either, as a peer picks the order. So no third reading satisfies both.

But that it is **unshown** is not forced. A node that holds the list and F's word sees that F did not name what the list kept, and can say so to the admins. It costs no rule, and a false alarm takes nothing.

## What held
- **Nodes with the same commits never read otherwise unshown**: 1500 plays of scenes with two who lie, and 500 each of three kinds with each of three excuses of the checks narrowed.
- **Who starts from the same and gives the same answers reads the same** (`tests/search.rs`, `the_order_of_answers_says_nothing`, and `orders` by hand). It did not before: one could be left with a question that the other was not.
- **Two admins who name different ends** are a fork that either ends for who is new, by one act (`two_admins_who_name_different_ends_are_a_fork_that_one_ends`). Who had a side keeps it until their user picks.
- **Two honest ends at once**: a grant that names one gives F nothing where the other is gone by, which is shown, until the two are joined.

## What the plays pass over
The excuses in `src/check.rs` that were narrowed hid nothing (`known` only where somebody honest names it; a fork of roles only where it touches the act; a date that differs only where a clock does). What hides the faults above is what no play does, or no check asks:
- nobody comes to be behind F who never had T, and no node forgets;
- nobody who lies dates anything ahead of now;
- words come with all else, and never by a road of their own;
- no check asks whom a store serves that no side would;
- `check_anew` stops after 30 answers and reports nothing; `check_spoken` skips an actor whose keys are forked; `check_ended` skips where a leave is in question.

## For Tess
1. What takes the place of an actor's word for its own commits once it has no role: neither having it nor leaving it out will do (issues/mint-admin-gone-forks.md).
2. Somebody once behind an account can for good have everybody new to what it minted asked whose the keys are, and have stores serve those it put out (Open, 1). Is it enough that this is shown?
3. Is it bearable that who left and might let others in can still do so until an admin puts them out (Open, 3)?
4. Is it enough that 1 under What is left of the first attack ends by an admin's act, and not at all where every admin was put out?
