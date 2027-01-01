# What still waits on a busy node
> Summary: Reads, listening ones too, run on committed views and wait for no writer. Left: how sync stands, a text session's save and merge on the UI thread, and a view held open.
> Priority: normal
> Tags: kit, app, osis, engine

- **`status`** and its listener take the node's lock: how sync stands is no fact of the engine. Give it stamps of its own, written at the end of a sync step for the things somebody follows, so that a watch reads it as anything else.
- **A text session** saves after a pause, and merges what others wrote, in the callbacks the app runs on its UI thread (`Dispatcher::Pump`). Saving is a write and waits its turn. Once osis runs callbacks on a thread of its own alone (notes/api.md, Stages), neither is on the UI thread.
- **A view held for long** keeps deleted pages readable and old state in memory. Today each lasts one call, so nothing pins one. A watch's `read` will hold one for as long as the app's closure runs: it ends after a bounded time, its later reads fail, and its watch is called again.
- **Untested**: `State::freeze` must freeze every cutoff. Dropping one fails no test.

Tess has not seen two answers given for her: a shred is complete once the reads open at it have ended, each lasting one call; a read during a sync round shows the state before the round.
