# Replace the role walk
> Summary: The plan for building spec/validity.md §1 and §5 (an act stands by its reasons, a loop of removals is a fork) in place of the walk: what goes and comes in osis-perm, the engine and above, the build order, traps, the tests owed with their controls, where the build is, the issues it closes.
> Priority: critical
> Tags: perm, engine, security

Why: notes/studies/removal-judgement.md. Oracle: roles-model `Judging::Spec` (`paths/loops.rs`), run under the names in `loops/tests/`. The spec's words are today's; the renames of removal, node thing, box and roster come first.

## Where the build is
On the branch `grommet-judgement-spec`. Steps 1 to 4 are done for osis-perm; the engine and all above do not compile until step 5. **Before step 5, settle issues/a-made-up-act-holds-up-a-trusted-removal.md**: the rule may change, and `judge.rs` with it.

**Done**: perm's judgement, content over it, both kept current, compared with the model after every update, batch and choice (notes/perm-paths.md; `core/perm/tests/it/paths/live.rs`). perm's tests pass, but `tools/policy.py` still lists code cites that name nothing now.

**One fault left in what is kept**: of 100,000 random worlds (1.3 million updates) two read otherwise than from scratch, in the node's own reading alone: worlds 35952338309 (a trusted removal kept undecided that should stand) and 44542271501 (after a commit is forgotten, the other way round). Untraced. From scratch agrees with the model in all of them. Replay: `one(N, …)` in `live.rs`; the large test finds them with `OSIS_FULL=1`, and the gate's size does not. If the rule changes, look first whether they are still there. The control "a fallen reason of a higher rank passed over" (`let all = false` in `Reading::judge`) also fails the large run only, so it is owed a small world.

**Perm's surface for the engine** (`Timeline`):
| | |
|---|---|
| `update`, `trust_what_stands`, `choose(picks)` | an update may come several times in a batch; trust moves at its end alone |
| `forks()` | the open loops and those trust settled, each its takings; `taking(w)`: author, actor (none for a close), thing |
| `paths().answers()` | the part of the trust set to keep on disk |
| `paths().undecided()` | the things an act of which is undecided in the node's own reading: where pending starts |
| `judge(c, ix, side)`, `stands(id, closes, side)`, `edges_as(side)`, `paths().closed(g, ts, side)` | `Side::Own`, or `May` and `Surely` of the open reading (spec/validity.md §5.3) |
| `takes_from(actor, thing, new)` | whether a write must carry a list (was `audits`) |
| `unanswered(actor, thing)` | a leave or finalize with no lowering since (was `lowered_unaudited`) |

A taking is named by its part as perm numbers it, `WriteId(commit, parts.len() + op)`, not (commit, op): closes are takings too. A grant has a list of values: `EdgesAt::get` gives the highest, `roster` the highest alive.

**Next, step 5**, by file:
- `sides.rs`: keep `persist` and `load` (of `answers()`), `choose_in`, `undone`; all else goes. `State::fork_pending` starts from `undecided()`. Its reach goes on along roles of the node's own reading or `edges_as(May)`. `Core::took` and `detect` go. `trust_what_stands` belongs where `took` is cleared (`engine/mod.rs`), before the node's unasked writes. A commit with `Origin::Local` is chosen by `choose` in the update that takes it.
- Own commits: `apply/receipt.rs` `writers_list` leaves out commits whose acts all fell and those that take from a grant its path rests on, in place of the span rule. `trusting_path` finds a counter-removal's path: the grants as they are with it chosen.
- `keys/read.rs`: `Side<'_>` becomes `paths::Side`. `end` and `key_part_valid` hand it on; `ground` asks `stands(…, May)`; `read_unspent` reads once as `May`, not per side.
- `sync/peers.rs`: `readings`, `grant_on_side`, `Counted` go. A stamp is taken where its path may give write. A delete is taken where its path surely does, or where it is stated as the stamp is and may; check that against spec/sync-store.md §4 first.
- `per_unit/opened.rs`, `engine/roles.rs`, `keys/lost.rs`, `engine/closure`: `forks_reaching(t).is_empty()` was a short way out; whether the open reading leaves nothing undecided does for it.
- `apply/validity.rs`: `judged_by`'s verdicts take a side, and `self_removal`'s `patched` view is `EdgesAt::set` to nothing.
- `engine/held.rs`: `writes_at` and `applied` went; `history_to`'s reader asks `history`.

Not begun: the engine's owed tests, own covers and spent keys under §5.3 above perm (perm's side of both is compared with the model, spent keys by ends and roles alone), step 6.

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
| the open reading encloses every side, in stamps, deletes and unspent keys | an undecided giving read as fallen |
| engine: a removal dated after one held first asks nothing | trust not moved after a batch |
| engine: both sides in one batch: pending; then a choice, and back | arrival order within a batch |
| engine: a counter-removal is a choice at its writer; one commit removing two who each removed its writer asks nothing | not chosen; the two chosen one after the other, each withdrawing the last |
| engine: a list leaves out what fell, and ends the fork elsewhere | it names it |
| engine: two ends of one grant, a key resting on both counts | the leave's end read as fallen |
| keys of a side: `ForkKeys` and core/sync `forks.rs` still hold | keys counted by author alone |

## Closes
issues/walk-open-readings.md 1 and 4 (3, a list naming a snapshot not held, stays: move it to an issue of its own), a-later-dated-removal-forks-everywhere.md, two-removals-of-one-actor-fork.md (the joiner only one of them had falls), store-sides-found.md, batch-removal-check-mid-batch.md, roles-model-fork-fails.md, perm-eval-cost.md. Measure side-judgement-work.md again. fork-ends-when-a-party-is-removed-everywhere.md: a removal by an admin on one side now ends the fork everywhere, until somebody removed dates back a removal of that admin; Tess's question there stays.
