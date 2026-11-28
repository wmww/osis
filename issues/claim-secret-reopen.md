# A claim's sync secret opens nothing it unlocks
> Summary: `take_claims` (engine/src/sync_ids/claims.rs) sets a claim's sync secret through `edit_epochs` without `flows::reopen_dependents`, which every other way of learning a secret runs; boxes keyed to that epoch (a history box naming superseded epochs) would stay unopened until a reload. Cause guessed: unchecked whether any such box exists for a claim's epoch.
> Priority: low
> Tags: engine, sync

An earlier bug had this shape (a sync secret learned by a node reading nothing of the thing opened nothing). `check_index` at each engine's end compares live against a rebuild, so a test reaching the case fails; none is known to. Check by a hand test: a node keeping S unread takes the public's sync claim at a step past epochs whose history box it holds, then `check_index` (or the superseded epochs held) before any reload.
