# Parts of sync not built yet
> Summary: Rules of the sync spec that osis-sync and its engine facade lack, by what they cost now: convergence, work, what status says.
> Priority: normal
> Tags: sync, engine

Built but untested: issues/sync-tests-owed.md. Spec and code disagreeing: issues/spec-code-gaps.md. The modules: notes/sync.md.

## Convergence
- **Stale copies** (spec/keys.md §15) are opened again only when the unit's read secrets move, not when the node gets secrets of the part's own thing.
- **Freed links** (spec/sync-compaction.md §1): a judgement waiting on a node blob asks nobody for it, and freed deletes wait neither for role entries nor for a complete pass.
- **Pieces** (spec/sync-judgement.md §1): a thing leaving a unit leaves its pieces there, and a non-writer's pieces reach a store only as deposits.
- **Two stamps on one entry**: a reader keeps its own where the lower one should win (spec/sync-store.md §6), so two writers need not settle.
- **Wraps** (spec/sync-store.md §6): a peer's entry does not count as lacking for its wrap.
- **Fill order** (spec/sync-streams.md §4): a body queued as not opening keeps its place when a read secret arrives.
- **Deposits**: clearing them at a blind store needs streams to carry each entry's deposited flag and size.
- **Acts resting on a verdict** wait for a complete pass of the unit alone. spec/sync-judgement.md §4 says so, spec/commits.md §4 wants also the unit of the role commit or purge. Settle which.

## Cost
- A stored copy waiting on a path's grants reads whole components of the timeline (issues/derived-state-recomputed.md).
- Records nobody claimed yet are all in memory (`waits::Loose`). Better: the engine names the records it awaits, and the store finds their carriers.
- `Engine::lost_due` writes a local row inside a check that should only read.
- Bodies that cannot be judged keep their bytes, or would have to be fetched again (notes/sync-read.md).
- An entry never to be opened (a keyset without history) is fetched all the same.

## Status and API
- A body a source dropped under a snapshot before showing it never counts as held there (spec/sync-status.md §2).
- A refused open is not reported to the user.
- A commit listing cannot say whether older commits may still arrive: nothing asks `history_complete` (spec/sync-status.md §3).

Not checked since 59e8279e65.
