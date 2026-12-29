# osis-sync on actors: what is slow or shown to strangers
> Summary: A test that takes about a minute; and a node that reads a thing by the public's grant shows its actor to whoever serves it.
> Priority: normal
> Tags: sync, tests, security

- **A reader of the public shows who it is** (spec/sync-opens.md §2 Whom to show): a dialer that reads a thing by the public's grant alone shows a peer the actor it holds the thing as, though no grant names that actor, so whoever serves a public thing learns which actors read it. Resolved by proving the public directly once it is a fixed actor with well-known keys (issues/public-as-normal-actor.md).
- **Slow**: `rest::a_change_ends_and_leaves_a_node_at_rest` takes about a minute, most of it the engine's in the step with the fork (opening seeds, `batch_ends`).
