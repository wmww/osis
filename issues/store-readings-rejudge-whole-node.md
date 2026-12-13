# A store's view re-judges the whole node per side at every change
> Summary: Where a node keeps a forked thing in a blind store or pending, every change re-derives `sides::Readings`: per side, a trial switch that re-judges the whole node and rolls back. World seed 79 (OSIS_FULL, three forks) costs about 156 CPU-s (626 G instructions), a quarter of it deriving this view (`readings_now` 25% of samples, 32% with its memo's checks; tools/cpuprof, one thread). Cause checked. Fix: keep each side's reading as a maintained derivation, which waits on which sides a store keeps (issues/store-sides-found.md).
> Priority: normal
> Tags: engine, tests

Replay: `OSIS_FULL=1 OSIS_WORLD_START=79 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain` passes in about 150 CPU-s. The counts below were taken when it cost about 1,800.

## The work, counted (one thread, `costs` per world step)
- The third fork step alone: 310 derivations of the readings, 1,466 whole-node re-judgings (`rejudge`), 99,547 commit judgements; the final quiet then about 2.5 derivations and 12 re-judgings per delivery, each re-judging the ~80 held commits and the waits' effects, about 1.5 s a delivery.
- Per derivation about 5 trials: one per side of each group of forks reaching a listed thing (`State::side_walks`). The three forks are on different things, so the sides add (2+2+...), not 2^3: this seed is linear in forks and in held commits, times the derivations, one or more per transaction.
- CPU profile: `readings_now` 63% of the run; the trials' `take_in` 56%, most of it `Waits::named_due` scanning effects a trust switch moved (47%). Debug builds compare a key's kept answer with a fresh run at the key's hits by powers (`memo::Memo`'s comparison schedules), so the comparisons no longer double the readings' cost.

## What it costs the gate
The world driver's 16 seeds (0-15, a process each) cost 305 CPU-s at 7afc32b429 and about 1,000 at bec508f261, of which the debug comparisons of the readings were about 40%; counting those per key cut seeds 0-3 from 1,554 G to 656 G instructions. Most of the growth is forks on things with removals no longer skipped (11da6af413: 566 to 1,067), each fork history paying this view; the pending state (00a347c1f8) added 104, the hold steps (cbcf0f9f8c) 114 over the same histories.

## Cause
`Engine::readings_now` derives each side's reading by a trial switch (`trial_sides`: `choose_in`, a whole `take_in`, rolled back). Its memo reads everything a trial read, so any write moves it, and the next `unit_head` or `gives` derives it all again. Cost per change: (sides) x (the whole node), where the node's own reading costs what changed.

## Direction
Each side's reading kept like the node's own: its verdicts and waits held per side and moved by what changed, so a change costs (sides) x (what changed). Which sides exist decides what is kept: enumerated assignments (today, capped by `SIDES_MAX`, 2^k for k forks reaching one thing) or one per distinct own side of the held epochs (issues/store-sides-found.md). Build it once that question is settled; an incremental store of every enumerated side would be thrown away.

Count test to add with it: a node keeping a thing in a blind store under 1, 2 and 3 forks, the work per delivered write (`validity: judged`) in proportion to the write, not to the node.

Slow seeds of the same shape, cause unchecked: world seed 371393660113 (`promises_hold_of_any_history_plain`; the `Quiet` after `Switch(0, 2)`, about 1,200 trial switches) and 352987838591 (a fork, `Switch(1, 0)`, `Switch(3, 0)`: about 310 s for the seed).
