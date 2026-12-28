# osis-sync on actors: tests that are off
> Summary: Two test files and the ears of osis-sync are off since each side of a connection is one actor, so nobody tries a hostile node's acts, or counts what is stored per thing, over sync.
> Priority: normal
> Tags: sync, tests, security

- **Off** (core/sync/tests/it/main.rs): `growth`; `bent` with harness/bent.rs, and the ears (notes/test-harnesses.md). They are written for accounts and links as they were.
- **Not covered meanwhile**: one revoked who goes on making things up and pushing them, told by the keys and seeds each revoked node holds; `attack.rs` has a part.
- **To cut**: `opens` and `driver/dials.rs` grew by some 500 lines.
- **Slow**: `rest::a_change_ends_and_leaves_a_node_at_rest` takes about a minute, most of it the engine's in the step with the fork (opening seeds, `batch_ends`).
