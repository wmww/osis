# actor-model
> Summary: The model of issues/design-pass.md, which its spec will be written from: where each rule is, what shows that it is needed, how the rules were read, the faults found, what is not in it.

In it: rules 1 to 6; levels of keys; several things, and actors behind each other; data keys as far as forks touch them; deputize and links; whom a blind store serves; people long apart and some gone for good; two who lie. The random plays have no data keys, deputized grants, links or stores: stories alone show these.

- `src/world.rs`: commits, successions, names, lines of keys. `src/read.rs`: a reading, from the commits held and the node's sides alone. `src/node.rs`: the sides a node comes to, and what it shows. `src/writer.rs`: what an honest node writes. `src/data.rs`: data keys beside a fork, and blind stores. `src/check.rs`: what is asserted after every step, and at rest.
- `tests/stories.rs`: each rule beside its absence. `tests/search.rs`: random plays, of two sorts: any acts in any order, and scenes that put together what the rules are about. `tests/attack_keys.rs`: an attack on the keys of nested actors, its stories stating what is still wrong, and plays that a reckoning of their own judges (`plays`: `RUNS`, `FROM`, `LIES`; `play`: `SEED`).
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
| the same | `Pending` | `who_has_no_side_seals_nothing` | no: below |
| the same | `Hands` | `crossed_revokes_leave_nobody_in_without_a_key` | no: below |
| two sides, one actor | `Theirs`, `Only` | `two_sides_behind_one_actor_come_to_rest`, `a_rival_end_of_nobodys_side_opens_nothing` | no: below |
| nested actors | `Sound` | `nobody_seals_to_a_key_that_is_due_itself`, `two_things_with_roles_on_each_other_come_to_rest` | yes |
| a thing read by itself | `Deep` | | yes |
| pre-fork keys | `Under`, `Tell` | `a_made_up_fork_hides_no_text`, `who_is_on_one_side_reads_the_same` | not in it |
| deputize | `Deputy` | `a_deputized_grant_has_two_ceilings`, `a_link_raises_and_goes_on_until_an_admin_ends_it` | not in it |
| blind stores | | `a_blind_store_serves_every_side_until_one_is_chosen` | not in it |
| a key of each end held | `Each` | `who_signs_with_a_key_of_each_end_counts_at_all` | seldom |

Why the search does not find some:
1. What is lost comes back by the vouch of who had it in time, and where nobody in had it, it is lost by the rules too. So no assertion tells the two apart at rest.
2. It adds forks that are shown, and takes nothing unshown.
3. Not drawn in the plays run: it takes several things to meet.

Of the rules on keys beside a fork, `Pending`, `Hands`, `Theirs`, `Only` and `Aside` are shown by stories alone: 300 plays of scenes with nested actors (`KINDS=t`) find nothing with any one left out. So the search says little of these together. Plays that take minutes are slow for their many commits, and mostly rest (`KINDS=t`, `SEED` 26, 111, 195, 468, 475 and 798 all do); but one such of `tests/attack_keys.rs` never does, so a play that does not finish is not to be passed over.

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
- A seed goes to no key that is due itself, or whose own seed is sealed to one that is, and so on; level by level. This alone brings two things with roles on each other to rest, without the rule of spec/actors.md §7, Left out, that no key may lead back to what it replaces.
- An end that only somebody out went on from is due itself: to everybody else it is no end.
- Who is not behind H does not add a seal to H that whoever gave the keys left out, unless H was let in since: they cannot tell why it was left out.
- Who made the keys of an end and is out seals them to those who are in.
- A seal to another side's end of some actor makes nothing due, as long as everybody whom that end is open to is in on some side: provisional, issues/keys-between-nested-actors.md.
- Which successions a node passes over behind an actor is a side of its own, kept with the actor: a thing read by itself from what was kept reads as all things read together (asked after every step). Worked out from nothing it may come out otherwise where things have roles on each other and there is a fork (`FRESH=1 KINDS=t SEED=389`), so it has to outlast a restart.
- T is pending only where a grant or a lowering is undecided.

## Faults found
- **What an honest list or vouch let in before its writer had heard**, and **a made-up leave that asks every newcomer**: issues/let-in-by-who-had-not-heard.md. The stories state today's outcome, and the search passes over the first (`Game::known`). The second needs nobody hostile: F leaves, its keys change later, and who hears of both at once is asked too.
- **Keys where another actor has a role behind one**: eight cases, among them one that never rests with honest people, and a leak by the provisional rule `Theirs`: issues/keys-between-nested-actors.md. Mends tried in a copy: notes/studies/nested-keys.md.
- **An actor lowered by whom it had let in**, and whose keys have changed since, can speak for nobody, and those it let in cannot speak for their own ground. So who comes new is asked, with everybody honest (`who_is_let_in_by_one_who_lowered_who_let_them_in_is_asked_where_all_rests_on_that`; the search passes over it as `lowered`).
- **Shut out though everybody is there** (`KINDS=t`, `SEED=793`): both X and Y are forked, one of several ends of F is due to one side and only the other opens it, so F is sealed nothing of H's. It is the last case of issues/keys-between-nested-actors.md with a fork in place of a loss.
- **What an independent attack found**: issues/attack-on-the-rules.md. `tests/attack.rs` states what should hold, each story ignored until it does.

## Not modelled
The optimization for the mint admin alone: it takes more than one rule (issues/path-keys.md). Path keys (they count as the key that signed them), who rotates data keys and when, `purge_on_replace` but for the guard, the bytes of anything.
