# actor-model
> Summary: The model of issues/design-pass.md, which its spec will be written from: where each rule is, the story that needs it, what the rules were read to mean, the faults found, what is not in it yet.

One thing T, the thing A behind the actor F that writes it, and one level of keys; levels, several things, nested actors, deputize and links come next.

- `src/world.rs`: commits, successions, names, lines of keys. `src/read.rs`: a reading, from the commits held and the node's sides alone. `src/node.rs`: the sides a node comes to, and what it shows. `src/writer.rs`: what an honest node writes. `src/check.rs`: what is asserted after every step.
- `tests/stories.rs`: each rule beside its absence. `tests/search.rs`: random plays. By hand: `cargo test -p actor-model --test search -- --ignored --exact large --nocapture` (`RUNS`, `FROM`), `controls`, and `one` (`SEED`, `LIES`).
- What strikes and upholds what is settled by roles-model's `Case`.

## Rules
Each is a variant of `Rule` in `src/world.rs`, and can be left out.

| rule of the issue | variant | shown by |
|---|---|---|
| 1, line | `Line`, `Before` | `one_rival_is_one_fork` |
| 1, levels | `Level` | nothing yet |
| 2, sides | `Side` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` |
| 2, shown | `Shown` | the search |
| 2, snapshot guard | `Guard` | `a_snapshot_takes_in_nothing_late` |
| 3, a vouch overrides | `Over` | `a_vouch_overrides_an_answer` |
| 3, lowerings | `Immune` | `a_date_takes_back_nothing_that_a_lowering_names` |
| 3, what it is against | `Against` | `a_vouch_says_nothing_of_what_its_writer_had_not_heard_of` |
| 3, in time | `InTime` | `nobody_speaks_for_what_came_after_the_date_of_the_change`, the search |
| 3, author still in | `Inner` | `what_somebody_in_wrote_is_named_whenever_it_comes` |
| 4 | `Wait` | `nothing_named_ahead_counts_but_a_text` |
| 5, an answer ends | `Answer` | `what_old_keys_make_up_is_a_fork_until_the_actor_answers` |
| 5, who answers | `Alone`, `Had` | `who_was_away_ends_nothing` |
| 5, rests on the role | `Rests` | `who_has_left_ends_nothing` |
| 5, names the one before | `Chain` | nothing: it saves room, and nothing fails without it |
| 6 | `Newcomer` | `a_founder_long_gone_asks_nobody_anything` |
| honest ends beside a fork | `Aside`, `Replace` | `each_side_replaces_by_its_own_reading` |
| the same | `Lasts` | `an_end_is_another_sides_only_while_there_is_one` |
| the same | `Pending`, `LeadsBack` | nothing yet: nested actors |
| a key of each end held | `Each` | `who_signs_with_a_key_of_each_end_counts_at_all` |

## How the rules were read
- A side settles only what is open without it. So what settles by reasons settles for everybody.
- "Before" and "after" a succession: by when the node came to go by it on T. A node that has had no role on T yet has no side there: all it holds came together.
- A commit signed with a rival end that the node does not go by is left out, and asks nothing by itself.
- The role a vouch takes to be named is that of the key it is signed with. F's own leave F names, and ends, with any role, by its admin key.
- A succession waits for the lowerings that made it due.
- An answer names the one before it only where its writer would say again each thing that this names.
- An end is another side's only while that fork lasts.
- T is pending only where a grant or a lowering is undecided.

## Faults found
- **A list lets in what old keys made up**, unshown: `a_list_lets_in_for_good_what_old_keys_made_up`.
- **A vouch for who is in outlives their being in**, unshown: `a_vouch_for_who_is_in_outlives_her_being_in`. The search passes over these (`Game::known`).
- **A made-up leave asks everybody new**, though F has answered, until an admin puts F out and lets it in again: `a_made_up_leave_asks_everybody_new_though_it_is_answered`.
- **A node that trusts leaves open what settles without trust** (search, `SEED=4366 LIES=1`): two nodes read otherwise, unshown. Two who lie are both admins of T there. A matter of loops (spec/validity.md §1.5), not of rules 1 to 6.

## Not modelled
Path keys (they count as the key that signed them), data keys, `purge_on_replace` but for the guard, the bytes of anything.
