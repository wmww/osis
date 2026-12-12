# A removed blind-store node pends a commit `MissingChain` at quiet
> Summary: World seed 54967349190 fails on main (at dcca5387c6): node 2, granted sync on thing 0 and removed, pends a commit `MissingChain` at quiet. Untraced.
> Priority: normal
> Tags: engine, sync, tests

**Replay**: `OSIS_WORLD_START=54967349190 OSIS_WORLD_SEEDS=1 cargo test -p osis --test it -- --ignored --exact promises::promises_hold_of_any_history_plain`: `node 2 pends at quiet: [(CommitId(3e7e7c1a7b4446d6..), MissingChain(Tid(Rzz7FNn7iYVVtXpl-g3L)))]` (`core/osis/tests/it/world/check.rs:129`). Found in the store-corrupt gate; it fails the same with that change's one check disabled.

History (15 steps, not shrunk): `[Mint(1), Run, Share(1, 0, 0, Admin), Write(0, 0, 1), Run, Remove(1, 0, 0), Write(1, 0, 1), Advance(1117686), Share(1, 0, 2, Sync), Restart(1), Share(1, 0, 1, Write), Remove(1, 0, 2), Write(1, 0, 1), Write(1, 0, 1), Quiet]`.

**Direction**: shrink it (`OSIS_WORLD_SHRINK=1`), name the pending commit and whose chain it lacks. Like the shape fixed in 9bc5acd6d3 (a pending commit's certificate copy), a removed node is the one pending: whether it should hold the commit at all once removed, or forget it (a commit pending for good is a leak, promise `close-leaks`).
