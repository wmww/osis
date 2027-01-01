# The UI thread waits on a busy node
> Summary: A read that listens takes the node's one lock, and all of the app's do, so the app freezes while sync applies or a commit is written. Plain reads run on committed views; the cure is that a watch does (notes/api.md, Stages).
> Priority: normal
> Tags: kit, app, osis, engine

Cause checked by reading: a tracked read registers its listener under the lock that gives it its value (`track.rs`). Kit's renders wait on it. A text session's merge, and an edit saving after a pause, take the lock to write. Typing does not.

**Direction**: a read of a watch is followed by what it read (`memo::Effects`), not by events named per kind of read. The writer, at the end of a step, names the watches whose reads may have moved; the dispatcher reads those again at the published view and calls the watch where an answer differs. So reading needs no lock, and the slots, filters and digests kept by hand go.

- What is taken at a view can have moved since: a value whose reads carry a stamp past the view's is due at once (no write falls between reading and following).
- `status` and the like are no fact of the engine: give them stamps of their own.
- A view open for long keeps deleted pages readable and old state in memory, so a reading ends after a bounded time: its later reads fail, and its watch is called again.
- **Untested**: `State::freeze` must freeze every cutoff. Dropping one fails no test.

Tess has not seen two answers given for her: a shred is complete once the reads open at it have ended, each lasting one call; a read during a sync round shows the state before the round.
