# A text's snapshot is over its size budget at ten edits per commit
> Summary: osis-bench `budget_text_snapshot_ratio` (by hand) measures 7.22 times the plain text at ten edits per commit, against a budget of 7. At a hundred per commit it passes.
> Priority: low
> Tags: crdt, bench

`cargo test -p osis-bench --test it -- --ignored budget_text_snapshot_ratio`. Either the snapshot grew (find the commit with `tools/bin-at`), or the budget was always too tight for this trace. Fix the cause or move the budget.
