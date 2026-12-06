# A thing lowered from read to sync stops its thing unit at once
> Summary: when a held thing's class moves from read to kept unread (a record grant lowered to sync by its mint admin's own node) its thing unit leaves the sync set at once, not by the release's timing (spec/sync-set.md §3 Stopping), so the own write that moved it is logged only under its kept unit, which the readers needing it may never hold. One ignored osis-sync test fails so.
> Priority: normal
> Tags: sync, engine

`holding::a_mint_admins_later_reader_reads_nothing_its_record_grant_lowered_to_sync_no_longer_gives_spec_sync_set_2` fails at holding.rs:739 `to Some(Sync): Alice reads T2 no more`. Cause checked by trace: node 2 mints T2 under T0, grants Alice sync on T2 and lowers T0's record grant to sync while nodes 0 and 1 hold no copy of T2. `Engine::thing_sync_now` gives a kept thing its kept unit alone, so node 2's thing unit of T2 leaves at once (only a thing that left the node closure keeps its units, `Closure::left_at`). Node 2 names T2's kept unit (store class) within T0's open; node 1 does not read T2 yet, so `kept_read_here` drops the naming. Once nodes 0 and 1 read T2 through T0 they name its thing unit, which node 2 no longer syncs.

Tried and dropped (no test passed by it): noting a read-to-kept move as left at read, so the thing unit syncs read beside the kept unit until released (`ThingSync` then needs both lists). Then:
- node 2's self-removal wait (`status::removal_done`) ends with no peer holding the commit: node 1, its account's own node, is skipped as one that "leaves by the same commit" (spec/sync-status.md §2), though it does not hold it yet, and Alice never shared the thing unit. Whether a self-removal should skip a sibling that does not hold it is a spec question.
- a variant (the record grant lowered to sync after nodes 0 and 1 read T2) left node 1 holding T2's kept unit at readers, shared with node 0 (which holds both commits), yet never getting them. Unexplained.

A reader also forgets a store's naming of a kept unit whose thing it does not read yet (`Opens::kept_read_here`), though spec/sync-set.md §2 (Kept units at readers) founds the unit on any such naming on a connection up now: a reader coming to read the thing later is never told again.
