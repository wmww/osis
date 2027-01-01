# Two random histories break a state held in pages
> Summary: On main two seeds of the paged-history property fail: an array in pages is refused where no page can go, and the reference rows of an aspect differ from its state. Untraced.
> Priority: normal
> Tags: engine, tests

`any_history_is_the_same_in_pages_large` (core/engine/tests/it/history/paged.rs) fails on main at e555c9b208 and at dea9ef9d48, each time:

`OSIS_PAGED_START=<seed> OSIS_PAGED_SEEDS=1 cargo test -p osis-engine --test it -- --ignored any_history_is_the_same_in_pages_large`

- **Seed 20838318771**: ``called `Result::unwrap()` on an `Err` value: Mismatch("a paged array needs a page sink")`` (core/crdt/src/codec.rs). A state is encoded in one piece that holds a paged array.
- **Seed 20838318784**: `references of Tid(KedvM-..) Ak("t:l.0"), Now: what is held less the rows: Delta({(.., Strong): -1, ..`. Rows stand for references the state does not have. Whether the state or the rows are wrong is not established.

Another seed of the same test, with another failure: issues/a-page-lists-one-less.md.
