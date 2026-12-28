# The UI thread waits on a busy node
> Summary: Every read in the app takes the node's one lock, so the app freezes while sync applies or a commit is written. The cure is reading on committed views (notes/committed-views.md): built in store and engine but for a few reads, not yet used by osis and kit.
> Priority: normal
> Tags: kit, app, osis, engine, tess-call

Cause checked by reading: every read goes through `Inner::eng`. Kit's renders, a text session's merge, and an edit saving after a pause wait on it. Typing does not.

## Left in the engine's views
- **`role_on`**: its check for refused writes reads rotation state on `Core`. Move that to `State`.
- **Expiry**: an aspect read past a part's expiry, before the writer has expired it, must read as a rebuild of the held bodies without the expired writes (`apply::atomic::rebuilt`, ported once to `Reads`), and a test holds this equal to what the writer then makes. Presence, paths, a thing whose creation expired and links into expired blobs need the same.
- **Reads not on `View`**: commit listings, history pages, `header`, text sessions, tracked reads' digests.
- **Untested**: `State::freeze` must freeze every cutoff. Dropping one fails no test.

## The design for osis and kit
- A writer step ends by publishing a view under the node lock. `osis` keeps the latest under its own short lock, and a read holds one view for its call.
- **No read runs the writer.** Today `Osis::locked` runs due work before each read. Instead a read judges from its view and its clock, and the writer runs on the node's own wakes.
- **Events are numbered before the view is stored**, so a callback for event n reads a view that has it. **Subscriptions register as of their view**: the dispatcher keeps a short ring of events and replays those since; one older than the ring gets a `Reread`.
- What a read finds (a type mismatch, a missing blob, a damaged placement) is queued for the writer.
- Tests: a read returns while a write holds the lock; an event between a render's view and its registration reaches it; reads on a published view with the writer parked halfway equal a reopened copy.

## For Tess
Both fine? A shred is complete once the reads open at it have ended, each lasting one call. A read during a sync round shows the state before the round.
