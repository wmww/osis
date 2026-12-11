# The stall rule judges a peer by its own connection's bytes, not by progress on what it owes
> Summary: The stall rule (spec/sync-streams.md §1) reads only what moves on the one connection: a hostile peer that keeps sending, or keeps a stream from its end, holds every wait on it (S heard out, `wait_synced`, deletes) while it stays connected, and an honest requester fetching owed bodies from a third source moves nothing there and is closed.
> Priority: low
> Tags: security, sync, spec

Both faces by reading, not run.

## Cause
A peer's progress is measured by bytes on its connection since its oldest owed answer moved (`OTHER_BYTES`, notes/sync-driver.md Stall clock), never by progress toward what it owes, and the connection cannot see work the peer does elsewhere.

## Faces
- **A peer that keeps moving is never stalled** (spec/sync-streams.md Stalling peers states it as a limit). Other bytes, either way, move the clock up to the byte bound at any rate. Caught up (spec/sync-status.md §1) needs both streams at their ends and heard out every source caught up; a source that pulls from the start again or answers a Pull with `more` without end stays connected and keeps S from heard out. A hostile peer pays bytes; reconnecting costs it nothing more.
- **An honest requester waiting on another source is closed**: it applies, reports and Pulls only once the bodies it owes are taken (spec/sync-streams.md §4 Flow control, Reports), and may fetch them from another source past the stall time (a fetch moves to a next source only after it). It redials and reads the messages in hand again: no data lost, a reconnect and those bytes.

## Direction
Judge a peer by progress on what it owes, in work per position reached rather than time, so an honest slow first sync (a large unit over a slow link) is not caught: a source keeping a stream from its end stops counting for heard out; a requester may say it is still applying (a frame counting as the owed answer's progress, bounded per message), or the report stops counting as owed while it names bodies it waits on.
