# osis-sync on actors: what is slow
> Summary: A test that takes about a minute.
> Priority: normal
> Tags: sync, tests

- **Slow**: `rest::a_change_ends_and_leaves_a_node_at_rest` takes about a minute, most of it the engine's in the step with the fork (opening seeds, `batch_ends`).
