# The test harness cannot forge a large snapshot
> Summary: Two seeds of the paged-history property fail as the harness encodes a forged snapshot with no place for its pages. No state is at fault.
> Priority: normal
> Tags: engine, tests

Seeds 20838318771 and 1131 of `any_history_is_the_same_in_pages_large` (core/engine/tests/it/history/paged.rs) fail with `Mismatch("a paged array needs a page sink")`, in the run without pages too:

`OSIS_PAGED_START=1131 OSIS_PAGED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored any_history_is_the_same_in_pages_large`

`forge_snapshot` (core/engine/tests/it/common/mod.rs) gives the encoder no sink, and the story gave it a false copy under a large key. It needs a sink, and its pages sent along.
