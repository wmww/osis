# A whole-read test fails once in a while with a corrupt store
> Summary: `api::a_whole_read_loads_at_most_its_bound` (osis `it`) failed in a gate and once in three by-hand runs with `Storage("store: store corrupt: unit missing")` at `api.rs:247` (the read after a reopen on a `MemStore`), then passed 32 runs in a row. A flake, so a bug. Untraced.
> Priority: normal
> Tags: store, tests

**Seen**: the bugs-c gate (on 3983581cdd, a sync status change that this test does not reach: one node, no peers), then `cargo test -p osis --test it -- --exact api::a_whole_read_loads_at_most_its_bound`: 1 of 3 failed. 20 runs of the copied binary and 12 more by cargo all passed. On main at 753b0c5918: 6 of 6 passed.

**Failing assertion**: `core/osis/tests/it/api.rs:247:44`: `called Result::unwrap() on an Err value: Storage("store: store corrupt: unit missing")`, from `db.at(t, k).get()` after the reopen with `read_limit` set.

**Direction**: the test is deterministic but for what runs beside it in the process (threads, a shared clock or cost counters?). Find what varies between runs: loop it under load (several copies side by side) to reproduce, then trace which unit is missing (paged state loading, notes/decode-bounds.md).
