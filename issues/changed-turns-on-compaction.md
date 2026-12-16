# When a thing last changed turns on what a node forgot
> Summary: `Osis::changed` reads the headers a node holds, so once a compacted commit is forgotten it answers an older change or the thing's creation, where a node still holding the header answers the write.
> Priority: normal
> Tags: engine, api, retention

Run: `B.sets("one"), C.snapshots(), wait(100 * DAY)` (engine history tests). A node keeping every body answers "one"'s stamp; every node that compacted and forgot the commit answers the creation. A node joining then holds only the snapshot and answers the creation too. Apps sort by it (libs/kit `Order::Changed`), so one list is ordered differently at two devices, and a note edited long ago falls to its creation's place.

**Cause**: `State::changed` (engine `apply/mod.rs`) takes the newest held content commit. A forgotten commit has no header (spec/history.md §12), and a snapshot is no change. It also orders by `min(ts, received)`, and `received` is each node's own.

**Direction**: `changed` goes from the API, the client port and the engine. When something was written is known only where history is kept (vision, History), and nothing else is alike at every node. An app that sorts by last edit keeps a time of its own: libs/kit (`Order::Changed`) writes one on the thing with each edit.
