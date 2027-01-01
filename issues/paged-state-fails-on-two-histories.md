# Two random histories break a state held in pages
> Summary: On main two seeds of the paged-history property fail: an array in pages is refused where no page can go, and the reference rows of an aspect differ from its state. Untraced.
> Priority: normal
> Tags: engine, tests

`any_history_is_the_same_in_pages_large` (core/engine/tests/it/history/paged.rs) fails on main at e555c9b208 and at dea9ef9d48, each time:

`OSIS_PAGED_START=<seed> OSIS_PAGED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored any_history_is_the_same_in_pages_large`

- **Seed 20838318771**: `Mismatch("a paged array needs a page sink")` (core/crdt/src/codec.rs). A state is encoded in one piece that holds a paged array.
- **Seed 20838318784**: `references of Tid(KedvM-..) Ak("t:l.0"), Now: what is held less the rows: Delta({(.., Strong): -1, ..`. Rows stand for references the state does not have. Whether the state or the rows are wrong is not established.

Both fail still where a removal loads the other records of its key (`Fragment::read_needs`, core/crdt/src/paging.rs; the test `a_key_stands_by_the_record_left_of_two`), which mended a third seed. What that one teaches: a count that falls below zero makes the node set a received commit aside as a fault, so wrong rows can show as a commit missing from history, far from their cause. `OSIS_PAGED_SHRINK=1` with `--nocapture` prints a shorter story, and told by hand over the seeds 0 to 17 of `alike` it gets short.
