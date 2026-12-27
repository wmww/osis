# osis-perm settles a part the model leaves undecided
> Summary: In one generated world of osis-perm's own property, a part of a fork that roles-model reads as undecided is read as decided by osis-perm, after two commits come under a trust set of three.
> Priority: normal
> Tags: perm, tests

`paths::live::kept_as_from_scratch_and_as_the_model_large` (core/perm/tests/it/paths/live.rs) fails at the gate offset 720282966555. Alone: `WORLD=738379484580 cargo test -p osis-perm --test it -- --ignored --exact paths::live::kept_in_world`:

`held [3, 9, 12, 10, 1, 2, 11, 0, 6, 4, 15, 13, 14, 8, 5, 7] trust {9, 10, 14} came [5, 7] gone []: part 12: model undecided true, here false`

Not traced: neither which of the two has spec/validity.md §5.3 right, nor since when. The trust set moves nothing by itself, so the first thing to try is the same world with the commits come in one batch.
