# actor-model
> Summary: The model of issues/design-pass.md, which its spec will be written from: where each rule is, what shows that it is needed, how the rules were read, the faults found, what is not in it yet.

In it: rules 1 to 6; levels of keys; several things, and actors behind each other; people long apart and some gone for good; two who lie. Not yet: the pre-fork keys issue, the optimization for the mint admin alone, deputize and links, blind stores.

- `src/world.rs`: commits, successions, names, lines of keys. `src/read.rs`: a reading, from the commits held and the node's sides alone. `src/node.rs`: the sides a node comes to, and what it shows. `src/writer.rs`: what an honest node writes. `src/check.rs`: what is asserted after every step, and at rest.
- `tests/stories.rs`: each rule beside its absence. `tests/search.rs`: random plays, of two sorts: any acts in any order, and scenes that put together what the rules are about.
- By hand: `cargo test -p actor-model --test search -- --ignored --exact large --nocapture` (`RUNS`, `FROM`, `KINDS`), `controls` (`ONLY`: one rule), `one` and `nodes` (`SEED`).
- What strikes and upholds what is settled by roles-model's `Case`, with sides asked last.

## Reasons first, sides last
**What no side can hold falls for everybody, whatever else is open. What is left open are the forks, the same at every node with the same commits. A node's sides answer these, and nothing else.** So outside a fork a reading depends on the commits alone. `check_reasons` holds every node to it after every step. Today's order, trust first, fails: issues/a-chosen-side-outside-the-open-reading.md.

What a node has left out stays out, also while some other fork below it is open.

## Rules
Each is a variant of `Rule` in `src/world.rs`, and can be left out. "Search": whether some hundreds of random plays find that it is; "seldom": one such run did, another did not.

| rule of the issue | variant | story | search |
|---|---|---|---|
| 1, line | `Line`, `Before` | `one_rival_is_one_fork` | yes |
| 1, levels | `Level` | `a_write_succession_asks_nothing_of_what_the_admin_key_signed` | no: 2 |
| 2, sides | `Side` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` | yes |
| 2, sides last | `Last` | `a_side_that_cannot_hold_is_offered_to_nobody` | no: 3 |
| 2, shown | `Shown` | | yes |
| 2, snapshot guard | `Guard` | `a_snapshot_takes_in_nothing_late` | yes |
| 3, a vouch overrides | `Over` | `a_vouch_overrides_an_answer` | yes |
| 3, lowerings | `Immune` | `a_date_takes_back_nothing_that_a_lowering_names` | yes |
| 3, what it is against | `Against` | `a_vouch_says_nothing_of_what_its_writer_had_not_heard_of` | yes |
| 3, in time | `InTime` | `nobody_speaks_for_what_came_after_the_date_of_the_change` | yes |
| 3, author still in | `Inner` | `what_somebody_in_wrote_is_named_whenever_it_comes` | yes |
| 4 | `Wait` | `nothing_named_ahead_counts_but_a_text` | seldom |
| 5, an answer ends | `Answer` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` | yes |
| 5, who answers | `Alone`, `Had` | `who_was_away_ends_nothing` | `Alone`, seldom: 1 |
| 5, rests on the role | `Rests` | `who_has_left_ends_nothing` | seldom |
| 6 | `Newcomer` | `a_founder_long_gone_asks_nobody_anything` | no: 3 |
| honest ends beside a fork | `Aside`, `Replace` | `each_side_replaces_by_its_own_reading` | `Replace` |
| the same | `Lasts` | `an_end_is_another_sides_only_while_there_is_one` | seldom |
| the same | `Pending` | none | no: 4 |
| nested actors | `LeadsBack` | `two_things_with_roles_on_each_other_come_to_rest` | yes |
| nested actors | `Sound` | `nobody_seals_to_a_key_that_is_due_itself` | no: 3 |
| a thing read by itself | `Deep` | | yes |
| a key of each end held | `Each` | `who_signs_with_a_key_of_each_end_counts_at_all` | seldom |

Why the search does not find some:
1. What is lost comes back by the vouch of who had it in time, and where nobody in had it, it is lost by the rules too. So no assertion tells the two apart at rest.
2. It adds forks that are shown, and takes nothing unshown.
3. Not drawn in the plays run: it takes several things to meet.
4. Nothing at all shows what it is for: where who is in is undecided, nothing is due by that reading. It may not be needed, or the model may be blind there.

`Chain` is no rule: that an answer names the one before it, in place of all that this named, saves bytes. Nothing fails without it.

## How the rules were read
- "Before" and "after" a succession: by when the node came to go by it on T. A node that has had no role on T yet has no side there: all it holds came together.
- A commit signed with a rival end that the node does not go by is left out, and asks nothing by itself. Who is behind the actor goes by every end of somebody in, and several of these are no fork to it.
- The role a vouch takes to be named is that of the key it is signed with. F's own leave F names, and ends, with any role, by its admin key.
- A succession waits for the lowerings that made it due.
- An end is another side's where who made it knew of the lowering by which they, or somebody it is sealed to, are out here; and only while that lowering is in a fork.
- An answer ends no more than the key that signs it would sign. So F, lowered to write, answers for content by its key for write, and what it says of content does not stand by ending the grant of who lowered it.
- Who replaces keys goes on from the last end made by somebody in. Where there is no other, one made by who is out is gone by until then.
- A key is due where it is sealed to a key that is no end. Of another actor's rival ends, only who is behind that actor, or has chosen, tells one from another: else one with a role there who goes by one and one who goes by the other replace for ever.
- A seed goes to no key that is due itself, level by level.
- T is pending only where a grant or a lowering is undecided.

## Faults found
- **What an honest list or vouch let in before its writer had heard**, and **a made-up leave that asks every newcomer**: issues/let-in-by-who-had-not-heard.md. The stories state today's outcome, and the search passes over the first (`Game::known`). The second needs nobody hostile: F leaves, its keys change later, and who hears of both at once is asked too.
- **Keys where another actor has a role behind one**: two sides that share an actor never come to rest, and two cases in which somebody still in has no keys: issues/keys-between-nested-actors.md.
- **An actor lowered by whom it had let in**, and whose keys have changed since, can speak for nobody, and those it let in cannot speak for their own ground. So who comes new is asked, with everybody honest (search, kind `r`; passed over there as `lowered`).

- **Not traced**, in scenes with nested actors: `KINDS=t` with `SEED` 292 (`end`) and 297 (`keys`), `KINDS=u` with 247 (`lost`); and `KINDS=t` with 26, 111 and 195 take over 30 s, so they may be the first case of that issue.

## Not modelled
Path keys (they count as the key that signed them), data keys, `purge_on_replace` but for the guard, the bytes of anything.
