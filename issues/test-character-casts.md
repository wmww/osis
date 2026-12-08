# Test casts named as characters
> Summary: Engine, sync and osis tests name peers Alice, Bob, Carol, Dave, Eve by a cross-file convention (Alice the admin at peer 0, Bob the writer removed, Eve a reader), about 3,500 uses in some 30 files; notes/terms.md (Examples stay examples) wants role names. Not renamed with the wording sweep: large churn in files the fork and convergence work edit.
> Priority: low
> Tags: tests

Biggest: engine `tests/it/validity.rs`, `src/rotation/tests_left_out.rs`, `src/apply/tests_addenda.rs`, `src/rotation/tests_forks.rs`, `tests/it/flows.rs`; sync `tests/it/holding.rs`, `grants.rs`, `reach.rs`; osis `tests/it/sharing.rs`, `watch.rs`; TLA `rotation/ForkGrant.tla`, `ForkSeed.tla` (node names "Bob", "Carol" in the models and their cfgs). Rename a file's cast to role letters (H, W, R, as notes/accounts.md uses) when the file is next rewritten; notes, spec and issues no longer use the characters.
