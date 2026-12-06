# Work grows with the cube of an actor chain's depth
> Summary: A node holding a chain of d actors, each minted with the one above, does about d³ work to sync it and to end-check it (debug instructions: 4.0 G at d 8, 13.8 G at 16, 86 G at 32, 794 G at 64): `Core::epochs` walks and views the whole record chain per thing, and its memo per thing reruns as any secrets of the chain change.
> Priority: normal
> Tags: engine, keys, performance

Counted with a since-deleted engine test (it minted the chain, granted its deepest actor admin on another thing, wrote that thing at the chain's top node and synced to a third node). Minting the whole chain in one commit instead of one per actor changes nothing (761 G at 64): the cost is in what follows.

Where it goes (cpuprof at d 32): 76% under the `epochs_of` memo, 59% in `ActorEpochs::add_derived` (its `may_derive` and `record_grant_gives` closures, role reads per derived epoch); reached from `flows::reopen_all` / `observe_secrets` / `ingest_secrets` in sync, and from the drop's `checked_index` (38%). Guessed mechanism: each `epochs(t)` views every thing up t's chain (O(d) views, a view's role reads also growing with d), and reopening the d actors' secrets one by one moves what every lower actor's memo read, so each is computed again: O(d) things × O(d) views × O(d) per view.

Lever: one memo hop per thing (`epochs(t)` from its mint admin's memoized epochs), so a change reruns only the things under what moved; the chain walk's `MAX_CHAIN_DEPTH` cut then needs another form (it is relative to `t`; see issues/derivation-one-hop.md). A scale check (notes/test-scale.md) at d and 10d once fixed; no default test mints a chain past `MAX_CHAIN_DEPTH` now.
