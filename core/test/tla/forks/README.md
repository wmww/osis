# Fork models (TLA+)
> Summary: One TLC model, `ForkEnd.tla`: whether "a fork has ended" is well defined over nested and overlapping forks. Kept while issues/fork-ends-when-a-party-is-removed-everywhere.md is open. One read key through a fork is keys/`ForkKeys.tla`.

## When a fork ends (`ForkEnd.tla`)
issues/fork-ends-when-a-party-is-removed-everywhere.md. Parties A, B, C of one account; candidate lowerings `a` (A removes B), `b` (B removes A, backdated: fork 1 with `a`), `c` (C removes B), `d` (B removes C before `c`: fork 2 with `c`), `e` (B removes itself), `f` (C removes A), arriving in any order. A side picks one lowering per live fork; the walk applies lowerings by stamp where their author stands. A fork ends when one author is removed on every side; ended forks are the least fixpoint. `../run.sh forkend`, each under a second.

| cfg | lowerings | result |
|---|---|---|
| `FE_all` | all | pass `Mono` (ending order does not matter), `Today` |
| `FE_probe` | all | **fails** `NeverEnds`, as a probe should: B's self-removal ends both forks |
| `FE_one` | all but `d` | **fails** `One`: B removes itself and C removes A, two winners |
| `FE_stays` | all but `f` | **fails** `Stays`: `c` ends fork 1, `d` reopens it |
| `FE_stays_final` | all but `d`, `f` | pass `Stays` |
