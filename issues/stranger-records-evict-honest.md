# A stranger's records evict honest records
> Summary: Past `RECORD_BUDGET` the least recently used record no connection holds goes, whoever it belongs to, so a party proving fresh node things (free, sharing nothing) evicts every honest peer's record: honest peers become first contacts (a reconnect costs O(shared) work, not O(change)), and what was waited for on them (spec/sync-set.md §3) or owed to them goes. Cause checked by a repro.
> Priority: normal
> Tags: security, sync

- **Repro**: `opens::repro_a_stranger_record_evicts_an_honest_one` (osis-sync `it`, ignored): `core/sync/tests/it/opens.rs` "a stranger's record evicted the honest one". A 20 000-entry filter makes a 26 KB stranger record; at the format's largest filter (2^22 entries, about 10 MB) a few dozen such connections pass the 256 MiB default.
- spec/sync-hostile.md §2 states this as a limit, but nothing in the model wants it: a record that shares nothing competes with one holding opens. The eviction drops the record's members (sources of S, waits, complete passes and own self-removal "out" judged on them), owed acts, `acked_pos` and its spent credentials.
- Fix: records charged to their source under a node-wide budget where a record holding no open competes only with others like it (notes/resource-budget-design.md, piece 3, with its Findings F1).
