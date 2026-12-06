# A store on a sync fork is moved past its removal only for some commit bytes
> Summary: osis-sync `deposits::a_store_on_a_fork_is_moved_past_its_removal_spec_sync_store_6` passes or fails with the bytes of the commits it makes, not their meaning: node 1 keeps S's entries on the old fork's head.
> Priority: normal
> Tags: sync, tests

Failing assertion (core/sync/tests/it/deposits.rs:685): `removed, node 1 holds nothing of S`. At that point node 1 holds 9 entries of S and its store head is not the head nodes 0 and 2 judge.

Cause guessed, not checked: something orders by commit or head ID. With branch `forks-build`'s write epoch (spec/wire.md §4 field 7) encoded as `[[n, nonce], [hops]]` it fails; with the same epoch as `[n, nonce]`, or with no write epoch at all, it passes. Nothing reads the field but the fork filter, and the test holds no dispute, so only the commits' bytes (and so their IDs) differ.

Next: find what picks node 1's head or moves the store (spec/sync-store.md §6 A store moves) by ID rather than by the heads' content; the test then passes for any bytes.
