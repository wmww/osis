# When a thing last changed turns on what a node forgot
> Summary: `Osis::changed` reads the headers a node holds, so once a compacted commit is forgotten it answers an older change or the thing's creation. An app sorting by it orders one list differently at two devices.
> Priority: normal
> Tags: engine, api, retention

Run: `B.sets("one"), C.snapshots(), wait(100 * DAY)` (engine histories): a node keeping every body answers "one"'s stamp, every other the creation. A forgotten commit has no header (spec/history.md §12) and a snapshot is no change; and `State::changed` orders by `min(ts, received)`, `received` being each node's own.

Direction: `changed` goes from the API, the client port and the engine. When something was written is known only where history is kept. An app that sorts by last edit keeps a time of its own on the thing: libs/kit, `Order::Changed`.
