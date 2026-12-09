# Verdicts: re-judgement derived from recorded reads
> Summary: Design (not built): every verdict a node re-judges as its inputs move (pend, apply, hold or drop, take a late copy, validity, need, may write, owe an addendum, ask, want, fetch, log again) is a key of a memo `Verdicts` table: its inputs are the reads `osis_base::memo` records while the verdict function runs, through a judging view that holds only stamped containers and the memo clock, so no input can be listed wrong or left out. Replaces the hand-keyed wakes (`apply::Wake`, ~25 `Core` work lists, `addenda_wake`, `cover_waits`, validity's stale sets, `Ground::inputs`) and their missed-wake checks. Inventory, what memo needs, cost, faces, deletions, build order, fit with the budget removal and the history redesign.

## The design
Convergence's principle (notes/convergence-design.md) is that every refusal is a verdict over what the node holds, judged again when an input moves. Under this design the second half is the memo system's job, never the caller's:
- **A verdict is a pure function** `judge(view, key) -> V` over a judging view (`Judge<'_>`), which exposes only stamped containers (store rows, the commits index by facet, the held set, records, timelines, blob holds, sync's rows and module state) and time only through the memo clock (`reached`, `until`, `bound`). Nothing else compiles: no `now()`, no `Waits`, no work list.
- **A `Verdicts<K, V>` table** is an `Effects` whose key set is bound to a stamped container (a `Feed` for its additions, `Removals` for its removals): the pending set, the parts not held as a body, the removals held, the rows shown. A subject entering is wanted, one leaving is unwanted; no caller wants a key by hand.
- **Acts reconcile.** The owner's act makes held state agree with the verdict (apply, drop, reopen, ask, fetch, write an addendum) and checks the state it changes first, so a settle repeated after a rollback, a restart or a confirming re-settle changes nothing. A settle's "moved" report is a hint, never the trigger of a one-shot edge.
- **One driver** runs the tables at each transaction's end, in strata, until none has a due key (a loop guard bounds the rounds). A table of stratum k reads containers written only by facts and by acts of strata up to k; a read of a later stratum's output is a debug failure, named from the reads memo recorded (the container names are already there for `Effects` cost reports). Within a stratum only declared monotone cycles are allowed (the node closure growing, `needed` shrinking). That keeps the fixpoint a function of the held set, whatever order keys settle in.
- **Time** is an interval on each settled value: the clock's wake list (`Engine::clock_next`) is the one timer, so a verdict that turns at a deadline (an expiry, a signal's keep bound, a `ts` ahead, a live bound) wakes then with nothing registered by hand.
- **Absence is a read**: a lookup of a key not held records its bucket stamp, and the key arriving moves it (`an_absent_key_moves_only_with_its_own_changes`). "A commit not yet held", "a record not known", "no source shows it" need nothing new.
- **Across transactions** a table's `due` reads the containers' logs since its last call; an undone stretch logs every key it moved for its followers (`memo::Undoable`). Tables are memory only: an open settles every key once, as today's open sweeps do (`reopen_all`, `addenda::all_due`, `stale_all`).

So the inputs of a verdict are exactly what its function read. A missed input is either a read through no container (a compile error under `Judge`) or an input the function never reads, which is a wrong verdict, visible in the function's own text, not hidden in a list somewhere else.

## Today: where verdicts are judged again, and how their inputs are named
Engine, by hand:
- **Pend and apply** (`apply::examine`): a pending commit is parked under `Wake` keys from `waits::wakes_of`, a list per `Reason` (`Record`, `Enters`, `Moved`, `At` for `ts` and `expires` only, `Thing`, `Open`), plus `Waits`' own indexes (`on_record`, `entries_of`, `on_epoch` with `epoch_follow`, `named_follow`), `lists_moved` set from `Core::put_meta` when a slot's body goes, `entered_due`, `open_due`, the blob waits (`walks`) and the reading-only budget's `Refused` caps. Checked by `lost_wakes` (a full scan, order tests only) and `check_walks`.
- **Hold or drop** (`retention::drop_stands`, already one function): re-run by `rejudge_drop` from each input's own path: `destroy`, `purge`, `valid_again`, `unhold_dropped`, `covers_stripped`/`uncover`, plus `drop_due` and `stripped_due`. Late copies: `takes_late`, re-run only through `lists_moved`.
- **Validity**: five stale sets (`stale_things`, `stale_authors`, `stale_under`, `stale_commits`, `stale_all`) filled at write sites; checked by `misjudged_on` and `checked_verdicts`.
- **Transaction-end work lists** on `Core` (`rollback_classes`, "work lists"): `drop_due`, `stripped_due`, `settings_due`, `none_due`, `asks_due`, `needs_due`, `lost_due` (`note_lost`), `pass_due` (`note_pass_due`), `kept_due`, `kept_things_due`, `freed_due`, `carriers_due`, `learned_due`, `forgotten_due`, `forgotten_names_due`, `handed_due`, `resnapshots_due`, `leave_due`, `addenda_due`, `names_moved`, `names_left`, `freed_waits`, `redeliver`, `timer_floor`. `put_meta` alone fans out to nine of them.
- **Addenda**: `gather` is woken by the `addenda_wake` index (`file_wake`, `note_changed`'s `wake`), its decide is an `Effects`; checked by `addenda::missed`.
- **Writing and covering**: `may_write_on` re-run by `wake_covers` over `cover_waits`, its inputs listed as "`created.0`, `keys.0`, `secrets.0` commits, `secrets`, `actors`"; compaction's `owe`/`wake`/`at`/`live_until`.
- **Paths**: `paths::Wait` is an `Effects` over `paths_unknown` (the closest thing to this design today), but it settles a hand-picked proxy (`openers`), not the verdict, and has its own `paths::missed`.
- **Timers**: `next_timer` takes the minimum of hand sources (TIMER rows, `leaving::next_due`, `compaction.next_at`, `fallen`, `apply::next_at`, walks), beside the memo clock's wake list.
- **Loose records**: `Loose::due` and `promote_loose`, keyed when `set_pending` or `parts_await` names a record.

Engine, already derived: `untaken_follow`, `epoch_follow`, `named_follow`, the addenda decide, the closure follow, kept scopes, own commits, certified, evidence, and the sync facade's cutoffs.

Sync: nearly every verdict is an `Effects` already (read, streams' wants, opens, store follow, life, leave, deposits, status, redeem). Hand remnants: `Ground::inputs` (a digest of read secrets, head and `role_moves` standing for "the inputs of S's verdicts"), the store's `Parked` entries with `lost_parks`, `moved_naming`'s walk of the opens a naming was stated in, the `touched` sets in read's owed and pieces.

The pattern behind most hand lists is read grain, not a missing concept: a stamped container is coarser than the verdict needs (a timeline is read whole per component; `by_aspect` and the grant histories are read by range, which stamps the whole map), so a finer index was built beside it by hand (`addenda_wake`, the stale sets, `cover_waits`).

## What memo needs
1. **`Judge<'_>`, the judging view** (engine.md's unbuilt "view type holding only stamped containers"): makes a missed read structural instead of found by sampled `memo::Checks`. Every verdict function takes it; `Tx` and `Core` are not reachable from it.
2. **`Verdicts<K, V>`** (built, `osis_base::memo`): `Effects` whose key set follows a container's `Feed`/`Removals`; `due` judges the keys whose reads moved and gives those the owner's held state disagrees with (`agrees`), again at every call until they agree, so an act lost to a rollback is retried. Its place in the fixed order (`Effects::in_stratum`) against containers marked as a later table's output (`Stamps::stratum`) is the strata check, debug builds only.
3. **Ordered range stamps**: a range read of an ordered `Indexed` map (`by_aspect` before a `ts`, a grant's history up to a `ts`, the commits on a thing) records an interval, moved only by a write inside it. Today a range read is a whole-container read (`maps.rs` `range`: `read_all`), correct but re-judging everything that scanned.
4. **Timelines at finer grain**: a part's validity and a removal's gathering read per grant history and per write status (issues/derived-state-recomputed.md items 2-3), not the whole component.
5. **Nothing for absence, time or cross-transaction moves**: built and tested. What verdicts must stop doing is reading the raw time (`tx.now()`, `core.now()`) and unstamped `Core` fields.

Facts no node keeps cannot be derived: a durable "listing read to its end" (issues/diverged-while-held.md) must be a stored row before a verdict can read it. That is a state gap, not a memo gap.

## Cost model
- **Memory**: per verdict key, one dependency per distinct (container, key) read; the tables' indexes map a written key to its followers. Subjects are what the node already keeps in memory (a pending commit, a part's `Meta`, a removal, a row), so the cost is a constant factor per subject, set by the grain of its reads. Coarser keys (one per aspect for covered drops, whose inputs are per aspect anyway) trade fewer dependencies for more work per move.
- **Per write**: its followers marked due; `due` costs writes since the last call times their readers, never the keys followed.
- **Per settle**: the verdict function, run only for keys whose reads moved. A spurious re-judge is a read wider than the answer: exactly issues/derived-state-recomputed.md, which becomes the ledger of this design's costs. A missed one cannot happen.
- **Fan-in**: a verdict reading a shared derived value (roles at now, a thing's epochs) copies its reads; a `Cutoff` row there keeps it at one read.
- **Self-reads**: a verdict reading its own act's output (a drop reading `Dropped`) costs one confirming settle per act.
- **Open**: every key settled once, O(subjects), as today's sweeps.
- **Against today**: a hand wake costs O(1) per subject but misses inputs; `Wake::Moved` already wakes every commit parked on it at any role move, so a pending verdict reading a whole timeline component is no coarser than today. Validity and addenda are where the design costs more until items 3 and 4 above land: counted at n and 10n before each lands (notes/principles.md, Check scaling).

## The tables (end state)
Strata in order; each replaces the hand paths named.
1. **Closure** (built as `Follow`; monotone growth).
2. **Pend** (key: each pending commit and stored late copy; value: the examination's outcome): `examine` split into a pure judgement and its act (applying, setting aside, diagnostics, `name_redeliver`); the blob walks become reads of held blobs. Deletes `Wake`, `wakes_of`, `pend_on`, `pend_keys`, `Waits`' parking indexes and follows, `lists_moved`, `entered_due`, `open_due`, `every_due`, `waits::wake`, `next_at`, `lost_wakes`, `walks`' wait index and `check_walks`. It also exposes "what awaits record t" as a `Cutoff` row, which the loose records, `needed` and sync's record blobs read.
3. **Validity** (key: each held commit): deletes the stale sets and `misjudged_on` (the memo comparison replaces it). Gated on timeline grain.
4. **Hold** (key: each part not held as a body, and each held part that may come to wait or drop): one function for `drop_stands`, `drops_invalid`, `takes_late` and `wait_again`. Deletes `rejudge_drop`'s call sites, `uncover`'s scan, `covers_stripped`'s wake, `valid_again`, `unhold_dropped`, `drop_due`, `stripped_due`, `put_meta`'s fan-out.
5. **Retention**: needed (`lost_due`, `needs_due`, `pass_due`, `note_lost`), may write (`cover_waits`, `wake_covers`, compaction's `owe`/`wake`/`at`, `none_due`), history (`settings_due`, `leave_due`), kept, handed, freed, forgotten, names, resnapshots, carriers.
6. **Flows**: addenda gather and decide in one table (deletes `addenda_wake`, `file_wake`, `note_changed`'s wake, `addenda_due`, `addenda::missed`); retake; paths settling the opened path, not `openers` (deletes `paths::missed`).
7. **Sync facade**: asks (`asks_due`), loose records (`Loose::due`, `promote_loose`), redelivery.
8. **Sync** (its own driver step, reading the engine's containers): the record blob verdict, parks (deletes `Parked`'s hand keys and `lost_parks`), naming statements per open (deletes `moved_naming`'s walk), and change of ground: a unit's logging again is due when any verdict of the unit went due (deletes `Ground::inputs`).

`check_missed_wakes`, `lost_wakes`, `lost_parks`, `check_walks` and `misjudged_on` all go; `memo::Checks` (a hit compared with a fresh run) is the one check, and `Judge` makes the read it would catch impossible to write. `check_index` stays (it checks the persisted index, not re-judgement).

## Faces
- **"Applied by a full scan, missed by the wakes"** (issues/order-plain-fails-on-main.md, seed 294126764479; cause checked here with a probe): the lost commit is a stored copy pending on its write epoch (`Reason::Epoch`, parked under `Wake::Thing`) whose one part, a signal, was dropped (`DropFor::Other`) and has since passed its keep bound. `takes_late` reads `past_signal_bound` at `tx.now()` and now refuses the copy, so a scan unpends it; `wakes_of` adds `Wake::At` for `expires` only, never a signal's bound. **Impossible by construction**: the pend verdict reads the time through the clock, holds until the bound, and the clock wakes it.
- **A record blob judged unneeded before the entry awaiting it** (issues/diverged-while-held.md): the verdict (`cert_blobs_missing`, an `Effects` already) never reads what awaits the records, and `record_epochs` answers "carries nothing" while the record or S's read thing is not held. **Not by construction alone**: the function must read the pend table's awaits row and answer "keep" where it cannot judge yet, never "unneeded". Once it reads them, its re-judgement is by construction; today the same read would be wrong silently, since `waits::awaits_record` reads `Waits::on_record`, an unstamped map.
- **A part dropped with its destroyed thing, later re-marked invalid, its late copy never woken** (gate5 review lead): `takes_late` admits a copy for `DropFor::Destroyed` and refuses it for `DropFor::Invalid`, but `put_meta` wakes the copy only when `body_gone` flips. **Impossible by construction**: the pend verdict reads the part's hold facet (`Facet::Part`), which the re-mark writes.
- **Forgetting moves a read** (order issue): goes with the budget removal (no forgetting).
- **Replacing judged unlike the whole state**, **a bad part outside the node closure**, **arrivals judged at any pass end**: wrong verdict functions (two derivations, a reason not judged, one shared `pass_due` set where each arrival's pass should be read), not missed inputs; each is a function to fix. Under the design the pass that brought an arrival is a stamped fact its need verdict reads.
- **A naming stated in the step a unit stops being kept unread** (cause guessed): by construction once each open's statement is a key reading the naming, if the guessed cause holds.
- **A position under an old class; a first sync stopped after its listing**: stored state, not derived; the incarnation rule and a durable listing mark are their fixes, after which "counts" and "first sync ended" are verdicts like any other.
- **Inputs first, second half** (notes/convergence-design.md piece 3: any move of a verdict's inputs is a change of ground): by construction, as above.
- **The setting as an input of a drop** (convergence piece 2): adding a read to the hold verdict, with no wake path.

## Build order
Each piece lands alone, deletes what it replaces, and names the tests it deletes; the order property and the sync differential are the oracles (no new protocol rule, so no model; the verdict functions are the spec's).
0. Memo: `Verdicts`, `Judge`, ordered range stamps, the strata check (base tests).
1. Pend (stratum 2), with the clock as its only time. Fixes the first and third faces.
2. Hold (stratum 4).
3. Retention tables and the sync facade's (5, 7); the history table comes with the history redesign.
4. Timeline grain, then addenda and validity (3, 6), each counted at n and 10n.
5. Sync (8): record blobs, parks, naming, change of ground.
6. Timers: `next_timer`'s hand sources go; the clock's wake list is the timer.

## Fit with the work in flight
- **Peer budget removal** (every role commit brought is held; no charges or marks): removes the one verdict that was no function of the held set (forgetting past a budget), so every role verdict fits a table. `Ground::inputs` loses `role_moves` there and goes entirely in piece 5; `release_entry` and the marks leave nothing to port.
- **History redesign** (a body is in history at t only while every setting in force since its replacement, by setting `ts`, kept it): a verdict over the per-AK setting timeline read as a range from the body's replaced-at, which only shrinks as settings arrive, and grows back only when a setting's validity or purge flips, which the table re-judges on its own. The fetch-back of a body a late setting with an earlier `ts` reaches is a want per row reading the same range. Build the redesign's judgements as pure functions of stamped reads with no new `_due` list, so piece 3 wraps them unchanged.

## Risks
- **Cost**: coarse reads become re-judgement storms where a hand index was fine-grained (validity, addenda); hence piece 4's grain work first, and counted-work guards.
- **Size**: `examine`'s split and replacing the transaction's end with the driver touch most of apply and retention, and many tests assert work lists directly.
- **Hidden cycles**: verdicts whose order today's fixed transaction end hid will fail the strata check; each is a design question, not a patch.
- **Acts that are edges**: any act written as "on change, do X" breaks under rollback and re-settle; acts must reconcile.

## Questions for Tess
None on the model: the design changes how the node re-judges, not what it judges.
