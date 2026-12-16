# Scale, budgets and performance
> Summary: What osis must scale to and the cost goals, how scaling is checked by counting work at n and 10n, size budgets, benches, memory checks, speed targets.

## Scale
What every build must handle, whatever the arrangement of things, roles and references:
- The sizes in vision/perf.md (Scale). It asks for hundreds of role changes on one thing, not millions: work in proportion to one thing's role history is acceptable, work in proportion to its content history is not.
- A change inside a huge value costs in proportion to the change. Large values stream: no whole value is ever needed in memory.
- Storage follows live data and the history a setting keeps, never the number of writes ever made (notes/growth.md).

## Cost goals
- Bytes transferred and stored are close to the size of what changed. A small commit carries a small fixed overhead; a thing never shared directly costs little more than its content.
- Round trips: a small constant in the incremental case; a holder that missed key changes may need one per change.
- Nothing a node already holds is sent again. Data reachable from many places is stored and transferred once per node.
- No unit must be synced whole: syncing one row, or one column, of a table is each efficient, without duplicating the table at rest or in transfer.
- Every operation costs in proportion to what it changes, never to the size of what holds it, to total data, or to history.
- Removing a holder costs in proportion to the rosters of what it could read and to those of its edits the other writers still hold.
- A role change that arrives out of order (stamped before role changes a node already holds on that thing) may cost in proportion to the role history after it on that thing.
- Connected nodes see each other's commits promptly, pushed, not polled.

## Scale checks
Default tests run one operation at size n and at 10n and count its work, never its time. `flat` (at 10n at most 2x + 2 the count at n) means O(change); `linear` (at most 15x + 15) allows O(n) or O(n log n). Engine checks: core/engine/tests/it/scale.rs, named for their shape (`_is_flat`, `_is_linear`). osis-sync's are `work_*` and `*_at_n_and_10n` tests beside each module, plus `growth::`. Sync checks still owed: issues/sync-tests-owed.md.
- A map or sequence of two or more elements pages above 3 KB: keep n and 10n on one side of that.
- Count rows before bytes: each write's 20 to 40 KB of fixed bytes hides a small term per commit.
- Debug-only checks read the store but are not counted. They are most of a check's wall time: cut its n, never the factor of ten.

## Size budgets and benches
- Budgets: `core/bench/tests/it/budgets.rs`, one `budget_<name>` each, set about 10% over the number in the source it cites.
- Benches: `cargo bench` (`core/bench/benches/`), by hand, in release, never gated.

## Memory checks
By hand, in release, each alone, as they read the resident set: engine `memory::eph_decoded_memory`, `eph_leftover_memory` and `big_map_apply_memory`; osis `scale::multi_gb_value_streams`. Set `GLIBC_TUNABLES=glibc.malloc.trim_threshold=0:glibc.malloc.mmap_threshold=65536`. Known failures: writing a huge map holds it whole (issues/paged-state-loaded-whole.md), and so does writing a large value (issues/api-deferred.md).

## Performance budgets
Targets, at 10^4 commits per aspect and 10^4 things per closure, release build, quiet box. Work beyond them needs a realistic case that misses them.
- A local write, read or received commit: under 50 ms. Node open: under 1 s. A sync step after one new write: under 100 ms. A late or out-of-order commit: under 500 ms, so replaying one aspect whole is fine. Rare events such as a removal: a few seconds.
- A blind store on a laptop disk: at least 1000 entries of 1 KiB logged, and deleted, per second in batches of 64.
