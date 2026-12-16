# Test casts named as characters
> Summary: Engine, sync and osis tests name peers Alice, Bob, Carol, Dave, Eve by a cross-file convention (Alice the admin at peer 0, Bob the writer removed, Eve a reader), about 1,700 uses in some 20 files; notes/terms.md (Examples stay examples) wants role names. Not renamed with the wording sweep: large churn in files the fork and convergence work edit.
> Priority: low
> Tags: tests

Biggest: sync `tests/it/holding.rs`, `grants.rs`, `reach.rs`; osis `tests/it/sharing.rs`, `watch.rs`; engine's are mostly gone with its old tests. Rename a file's cast to role letters (H, W, R, as notes/accounts.md uses) when the file is next rewritten; notes, spec and issues do not use the characters as a cast.
