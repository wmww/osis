# A losing record blob is fetched twice under one holding
> Summary: Since `actor.0` (the commit making a thing an actor stays among its current key commits, so public key records name one more commit and its records), the reader and the minting node in `osis-sync` `first.rs` each log a record blob carrying different records under every member's unit, each fetching the other's twice under read and keeping neither. Cause guessed: a record blob that loses leaves the own store with no tombstone (spec/permissions.md §4 Logging certificates) while a source still lists it, so it is fetched again; spec/sync-streams.md §4 wants one fetch per holding.
> Priority: normal
> Tags: sync, engine, tests

- Failing: `first::a_blob_is_fetched_once_per_holding_whatever_units_carry_it_spec_sync_streams_4` (core/sync/tests/it/first.rs:165, "node 2 fetched from node 0 again under one holding: [(BlobId(d446..), [Some(Read), Some(Read)])]") and `first::what_a_reader_fetches_and_drops_does_not_grow_spec_permissions_4` (first.rs:186, "node 0 fetched what it does not keep again under one holding"). Both pass with the actor mark inside `keys.0`.
- Unchecked: why the two nodes' record sets differ at quiet (which record the extra current key commit brings to one side only), and whether the refetch is the store's or the blob counting's.
