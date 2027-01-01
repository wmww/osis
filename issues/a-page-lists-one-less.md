# In pages a write of an empty set is missing from history
> Summary: One random history lists a commit's `set {}` on an aspect in a state without pages and not in one with them. Untraced; main has it.
> Priority: normal
> Tags: engine, tests

`any_history_is_the_same_in_pages_large` (core/engine/tests/it/history/paged.rs) fails on one seed, on main at 325fad1387 as in a branch on 80b0c360d1:

`OSIS_PAGED_START=885888675541 OSIS_PAGED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored any_history_is_the_same_in_pages_large`

> step 15 of seed 885888675541, Ok(true) at node 1: t:a.0 history (left: in pages, right: without)

The two lists are alike but for `#12: Some("set {}")`, which the one without pages has alone. Which is right is not established: by spec/history.md §3 what is in history turns on the settings and on when a write was made and replaced, never on how a state is held, so one of them is wrong. Where to begin: when #12 counts as replaced, and whether a set left empty has a live write, in each.
