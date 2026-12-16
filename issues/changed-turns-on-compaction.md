# When a thing last changed turns on what a node forgot
> Summary: `Osis::changed` reads the headers a node holds, so once a compacted commit is forgotten it answers an older change or the thing's creation, where a node still holding the header answers the write.
> Priority: normal
> Tags: engine, api, retention

Run: `B.sets("one"), C.snapshots(), wait(100 * DAY)` (engine history tests). A node keeping every body answers "one"'s stamp; every node that compacted and forgot the commit answers the creation. A node joining then holds only the snapshot and answers the creation too. Apps sort by it (libs/kit `Order::Changed`), so one list is ordered differently at two devices, and a note edited long ago falls to its creation's place.

**Cause**: `State::changed` (engine `apply/mod.rs`) takes the newest held content commit. A forgotten commit has no header (spec/history.md §12), and a snapshot is no change. It also orders by `min(ts, received)`, and `received` is each node's own.

**Direction**: what every node holds is the state, whose writes keep their stamps through any snapshot. The newest stamp among them is alike everywhere, but for a write a later one removed without a trace (a swept delete, an expired write). It names a time and maybe an author, not a commit, so `changed` would return less than a `Stamp`. Settle first what the API promises.
