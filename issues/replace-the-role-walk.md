# Replace the role walk
> Summary: The plan for building spec/validity.md §1 and §5 (an act stands by its reasons, a loop of removals is a fork) in place of the walk: what goes and comes in osis-perm, the engine and above, the build order, traps, the tests owed with their controls, which hand worlds stay true, the issues it closes.
> Priority: critical
> Tags: perm, engine, security

Why: notes/studies/removal-judgement.md. Oracle: roles-model `Judging::Spec` (`paths/loops.rs`), run under the names in `loops/tests/`. The spec's words are today's; the renames of removal, node thing, box and roster come first.

## What goes
| where | what |
|---|---|
| perm `paths/walk.rs` | passes and restarts (`run`, `step`, `Comp`, `Event`, `Journal`, `truncate`), verdicts, `audit`, `keeps`, seeds (`seeds*`, `reseed`, `seed_new`, `presses`), `settle` with `failing`, `void_of`, `plain_round`, `restored`, `span`, `would_apply`, `dropped_by`, `candidates`, `contested*`, `seeded_by`, `cannot_stand_beside`, `trust_matters` |
| perm `paths/mod.rs`, `timeline.rs` | `forks_of`, `switch`, `probe`, `countered`, `deciding`, `void_trusted`, and what only passes the above on |
| engine `sides.rs` | `held_first`, `tell_untold`, `untold`, `own_spans`, `with_trusted`, `feed*`, `SideWalk`, `side_walks`, `assignments`, `SIDES_MAX`, `every_side_tried` |
| engine elsewhere | `keys_on` a side (`keys/read.rs`), the per-side loops in `keys/lost.rs`, `per_unit/opened.rs`, `sync/peers.rs`; the span rule in `apply/receipt.rs` `writers_list`; `dropped_by` in `engine/held.rs`; `restored` in `flows/links.rs` |
| osis, proto | `ForkSide`, `ForkFound.side`, `choose_side(id, side)`: a fork is a list of takings, a choice names one (spec/wire.md §11.2, methods 41 and 42). A public API change: show it to Tess |
| tests, models | perm `tests/it/paths` `incremental.rs`, `single.rs`, the walk's `counts.rs`; roles-model's walk with its controls and `story` sides, once nothing compares with it |

Stay: compiling a commit to hops and needs, interned grants, `walk/could.rs`, paths, evidence, lists, content's point queries, closes and makings.

## What comes
- **perm, one reading**: per act its verdict; per grant its acts and those resting on it, by key; each list a set. An act arrives: look it up, open what hangs on it, settle that (the study, Keeping it current).
- **perm, two layers.** The open reading (nothing trusted) has three answers: stands, falls, undecided. The node's reading settles only what that leaves undecided, by the trust set. Stores and spent keys read the first (spec/validity.md §5.3), all else the second. With no fork held they are one.
- **engine**: the trust set, moved after each batch and each choice (§5.1). Only takings undecided in the open reading need keeping on disk: any other stands by itself in the reading before the batch.
- **`may` and `surely` on a grant and on content**, in place of a loop over sides.

## Order
1. Delete the walk, the sides code and the tests that speak of them. perm need not build between.
2. perm: acts, settling, loops, from scratch only. Compare with `Judging::Spec` on `features::any_world` and `features::mostly_removals` (`any_world` alone seldom makes a fork), close and purge worlds. The generators are test code of roles-model: make them public first, as perm depends on its library.
3. Content over it: cuts are all standing lowerings; the re-grant clause.
4. Keep it current, against 2 after every act.
5. Engine: trust set, choosing, pending; then the open reading for stores and keys; then the list writer.
6. API, wire, notifications, app. Then notes: perm-paths.md anew, forks.md, removal.md, write-path.md, reference-models.md. Code cites of spec/validity.md §1, §2.1 and §5 move with it: `tools/policy.py` lists those that now name nothing (56), and fails until then.

Vouching (notes/studies/removed-acts.md), if Tess takes it, is one more way to be given in §1.4, after step 4. It needs no change to loops or trust.

## Traps
- **A leave needs something to leave.** Letting one stand where the grant gave nothing looks harmless and is not: in a ring settled by trust it takes one removal out, and with it a trusted one falls, unshown (`a_leave_of_nothing_undoes_no_trusted_removal`). But for keys such a leave is an end that stands (spec/commits.md §2 Basis), read after judging.
- **A grant below admin with no list only gives.** Read as a lowering that names nothing, an unaware grant of write takes an admin down.
- **Giving and taking are two acts**; trust holds up the second alone. What fell is trusted no more.
- **The kept state in `loops/tests/live.rs` is not quite the spec**: where a new act touches a loop that trust had settled it can drop a trust the spec keeps (3 of the 2,000 worlds of its default test). The two layers above avoid it, not run.
- A trusted removal can stand though its author is out (the ring). Its key does not count then, as its `keys.0` part is content; the next writer rotates.
- **One undecided removal is read two ways at once** (spec/validity.md §5.3): it strikes, and it answers an earlier removal. Read one way for both, a store drops content a side needs (`a_removal_that_answers_is_open_too`).
- **An answer in an open fork only adds trust.** One that also withdrew an earlier answer would have two questions take turns for ever (`an_answer_is_not_asked_again`).
- One reading for all sides is wider than the sides: a store may serve a role put together from two sides, and a key may wait that falls on each side by another way.
- A second removal of somebody already out strikes: content, snapshots, purges and destructions too. Addenda mend plain content alone, so a purge or snapshot that only the first remover had falls with the second (issues/addenda-gaps.md).
- An honest list never names what is dated after it, as a node stamps above all it holds (spec/crdt.md §2.2). So no clause speaks for that; generators must not make it either.

## Tests owed
Each with the control that must fail:
| test | control |
|---|---|
| act by act, any order, reads as from scratch and as the model | one opened act left out |
| what falls alone moves no reading that trusts what stood | trust kept in what fell; in what a write gives; idle leaves |
| a loop with no trust is shown, one taking its own ground is not | step 1 off |
| the open reading encloses every side, in roles, stamps, deletes and unspent keys | an undecided giving read as fallen |
| engine: a removal dated after one held first asks nothing | trust not moved after a batch |
| engine: both sides in one batch: pending; then a choice, and back | arrival order within a batch |
| engine: a counter-removal is a choice at its writer; one commit removing two who each removed its writer asks nothing | not chosen; the two chosen one after the other, each withdrawing the last |
| engine: a list leaves out what fell, and ends the fork elsewhere | it names it |
| engine: two ends of one grant, a key resting on both counts | the leave's end read as fallen |
| keys of a side: `ForkKeys` and core/sync `forks.rs` still hold | keys counted by author alone |
| cost at n and 10n: an act that falls; a grant; k removals of one actor | the whole read again |

## perm's hand worlds
Run in roles-model with `Judging::Spec` in place of the walk; perm's own were not run.
- **Hold as written**: the other mirrored worlds of `hand.rs`, `hand_content.rs`, `hand_purge.rs` (some 35).
- **Still true but for the control or the drop they also assert**: the link worlds, `a_removed_admins_lowering_after_the_removal_holds_nothing`, `nothing_through_the_removed_grant_is_exempt`, `a_timed_self_removal_…`, `a_write_clearing_the_flag_…`, `a_commit_of_several_writes_…`, `a_commit_whose_drops_together_…`, `a_frontier_less_removal_…`, and the content worlds that end on `any_cut` or `own_cut`. Rewrite each by outcome, reading it first: this list is from the assertion that failed.
- **Another outcome now**: `a_write_after_two_cuts_…` (a list speaks for nothing dated after it); `a_finalize_ends_…` (write is enough to finalize an ended admin); worlds of parts falling together; `a_removal_of_two_hops_…`, `a_made_up_key_…`, `masking_lowerings_…`, `two_nodes_removing_each_other_…` (open where a date decided).
- **Only of verdicts, seeds or idle writes, so they go**: `a_forks_seeds_…`, `a_grant_applying_nowhere_…`, `a_list_keeping_what_unmakes_…`, `a_lowerings_check_…`, `a_lowering_whose_drops_…`, `an_end_judged_at_its_key_…`, `an_unapplied_grant_…`, `a_remover_keeps_what_it_received_first`, `the_audit_puts_…`, `with_honest_writers_…`, `each_lowering_judged_once`, `voided_then_judged_again`, `keeps_passes_over_…`, `a_lowering_whose_own_path_falls_…`, `a_commits_later_part_…`, `lists_trust_seeds_forks`.

## Closes
issues/walk-open-readings.md 1 and 4 (3, a list naming a snapshot not held, stays: move it to an issue of its own), a-later-dated-removal-forks-everywhere.md, two-removals-of-one-actor-fork.md (the joiner only one of them had falls), store-sides-found.md, batch-removal-check-mid-batch.md, roles-model-fork-fails.md, perm-eval-cost.md. Measure side-judgement-work.md again. fork-ends-when-a-party-is-removed-everywhere.md: a removal by an admin on one side now ends the fork everywhere, until somebody removed dates back a removal of that admin; Tess's question there stays.
