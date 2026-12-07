# The UI thread waits on a busy node
> Summary: kit renders on the UI thread and every osis read there takes the node lock, so a re-render waits for whatever holds it (a sync apply, a commit): the app freezes while sync works. Target: reads from the last committed state; design and build plan in notes/snapshot-reads-design.md (persistent index state, committed views, reads as a function of view and time, derived values checked by their stamps, the view's due set and time intervals, the writer on its own wakes).
> Priority: normal
> Tags: kit, app, osis, engine

- Where it waits: kit render reads (`Data` reads through `Osis`), `settle` running a session's merge (it commits pending typing and reads the merged text), `TextSession::edit` saving inline after a pause when no runtime arms the idle timer.
- Not waiting: `splice`/`text` during a save in flight (test `text::text_keystroke_does_not_wait_for_a_save`).

## Design
notes/snapshot-reads-design.md: the state model, the probes, the rejected options and the build plan in seven pieces. Cause checked by reading the code: the wait is the one `Inner::eng` mutex, and every read goes through `Reader { e: &mut Engine }` under it.
