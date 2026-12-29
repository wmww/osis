# Parts of sync not built yet
> Summary: Rules of the sync spec that osis-sync and its engine facade lack, by what they cost now: convergence, work, what status says.
> Priority: normal
> Tags: sync, engine

Built but untested: issues/sync-tests-owed.md. The modules: notes/sync.md.

## Convergence
- **Freed links** (spec/sync-compaction.md §1): a judgement waiting on a node blob asks nobody for it, and freed deletes wait neither for role entries nor for a complete pass.
- **Pieces** (spec/sync-judgement.md §1): a thing leaving a unit leaves its pieces there.
- **Two stamps on one entry**: a reader keeps its own where the lower one should win (spec/sync-store.md §6), so two writers need not settle.
- **Wraps** (spec/sync-store.md §6): a peer's entry does not count as lacking for its wrap.
- **A false wrap taken before the key comes** shuts an entry: a reader without a key of the unit's thing takes an entry under the wrap of whoever gives it first, and once the key comes does not look at what other sources showed (`Streams::best_wrap`, `stage`). Direction: keep the announcements of an entry that did not open, and try them as it is opened again (`store::follow`, `Shut`).
- **An entry with purged data may be fetched and dropped without end** (read, never seen): `would_leave` (`read/judge.rs`) lets a blob that gives a missing part be fetched though it carries purged data too; if it then cannot open, it must leave, and is fetched again. Direction: fetch it only where it would open now, or leave a tombstone until a new secret of the unit arrives.
- **Fill order** (spec/sync-streams.md §4): a body queued as not opening keeps its place when a key arrives.
- **Acts resting on a verdict** wait for a complete pass of the unit alone. spec/sync-judgement.md §4 says so, spec/commits.md §4 wants also the unit of the role commit or purge. Settle which.

## Cost
- Creation and actor records nobody claimed yet are all in memory (`waits::Loose`), small, and only by who has a role on the thing whose unit brings them. Better: the engine names the records it awaits, and the store finds their carriers.
- Bodies that cannot be judged keep their bytes, or would have to be fetched again.

## Status and API
- A body a source dropped under a snapshot before showing it never counts as held there (spec/sync-status.md §2).
- A refused open is not reported to the user.
- A commit listing cannot say whether older commits may still arrive (spec/sync-status.md §3 History complete).

Not checked since 59e8279e65.
