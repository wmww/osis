# The second of two grantees granted back to back loses its keys
> Summary: Seen while writing the sync `grants::reader_account` fixture: of two holders a writer grants one after the other, the second ends without its keys, and its locator redeem stays pending. Not reproduced yet.
> Priority: normal
> Tags: sync, keys, tests

A face of issues/diverged-while-held.md.

- Reported by a worker without a script. The fixture as landed (grants in separate writes, each after `take_holder_keys`, then `tell` both, `discover` both ways) passes.
- Tried without reproducing: the same grants in one write, Read and Sync roles, with and without `discover(1, 2)`/`discover(2, 1)` and a paired second node. The fixture's `discover` calls may be the workaround: start by dropping them in variants of grant order and timing (a run between grants or not, tells before the second grant).
- Once reproduced: a focused sync test of the grantee reading the thing and its redeem completing, then the cause.
