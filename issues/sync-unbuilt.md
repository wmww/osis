# Sync: rules of the spec not built, and small faults
> Summary: Rules of the sync spec that osis-sync and the engine's facade lack, and small faults of theirs, by what they cost now: a reader shut out of an entry, work without end, entries left behind, what status and a redeemer are told.
> Priority: normal
> Tags: sync, engine, status

The modules: notes/sync.md.

## What a node holds
- **A false wrap taken before the key comes** shuts an entry. A reader without a key of the unit's thing takes an entry under the wrap of whoever gives it first, and once the key comes does not look at what others showed (`Streams::best_wrap`). So a hostile peer keeps a reader from it. Direction: keep the announcements of an entry that did not open, and try them as it is opened again (`store::follow`, `Shut`).
- **Wraps** (spec/sync-store.md §6): an entry that a peer holds under a wrap that does not open does not count as lacking there, so nobody gives it again.
- **An entry with purged data may be fetched and dropped without end** (read, never seen): `would_leave` (`read/judge.rs`) lets a blob that gives a missing part be fetched though it carries purged data too; if it then cannot open, it must leave, and is fetched again. Direction: fetch it only where it would open now, or leave a tombstone until a new secret of the unit comes.
- **Freed links** (spec/sync-compaction.md §1): a judgement that waits for a node blob asks nobody for it, and the delete of a freed piece waits neither for role entries nor for a complete pass, as other deletes do.
- **Pieces** (spec/sync-judgement.md §1): a thing that leaves a unit leaves its pieces there.
- **Acts that rest on a verdict** wait for a complete pass of the unit alone, where spec/commits.md §4 wants one of each unit that the verdict's inputs are under. Settle which.
- **Fill order** (spec/sync-streams.md §4): a body queued as not opening keeps its place when a key arrives.

## What is told
- **A write that a source dropped under a snapshot before showing it** never counts as held there, where this node still has to hold it (spec/sync-status.md §2): `status` says syncing though all is there.
- **Whether older commits may still come** (spec/sync-status.md §3 History complete): a listing of commits cannot say.
- **Who redeems a link that has ended** is told, an hour later, that nobody answered. The peer reached knows, and has no way to say so. Direction: one who proves an actor that had a role on a thing the peer reads, and has none now, is told what ended it (spec/sync-opens.md §6): then `Engine::link_ended` answers.
- **A clock that reads the same time at every boot**, as on a small machine with no battery for its clock and no network time: a node restarted within `PASS_WAIT_MS` counts no time as waited, so while a recorded peer is away no complete pass of it ever ends. Other rows dated by wall time stall likewise. A mend writes down how long a run lasted.
