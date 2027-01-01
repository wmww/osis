# Rust API: implementation
> Summary: How the `osis` crate is built over the engine and sync: the one lock, how outputs leave it, closing, writes, the costs of commit listings, text sessions. Files: the module docs of `core/osis/src`.

- **Reads** read the view the last hold of the lock published (notes/committed-views.md), and wait for no writer.
- **The handle** is one mutex over the `osis_sync::Node`, which owns the engine. After a call that committed, `locked` steps sync and queues events; callbacks and waiting futures run off the lock.
- **A client's requests** are served only by the loop that feeds the node its inputs, after its step and off the lock. So no API call runs one, and a caller holding a lock of its own never waits on one.
- **Outputs of sync**: none without a runtime; a tokio task owning the connections; or `internals::ManualNet`, the tests' network.
- **Closing**: osis's own short-lived uses take handles that are not counted. `close` waits without a limit until the store is closed. Engine calls on a multi-thread runtime run in `block_in_place`.
- **Writes** record their operations, checked as they are recorded, and build the commit under the lock at `commit`. The recorded list is also what a write at another node carries.
- **Sharing**: `set_role` takes the actor's first way and goes on until none is left. A joiner of a link is revoked in one commit with what let it in.
- **Notifications** are noted where a problem is found and written after the call's own work.

## Commit listings
One rule, `listing::listed_part`, serves listings and undo alike.
- A page costs the places walked. `in_effect` and `reverted_by` scan the commits after each one listed, so reading an aspect from its oldest costs a page times its length.
- Listeners cost nothing until an open's first one, and nothing on an aspect nobody listens to.
- A part leaving at its keep bound changes no state, so its aspect's timer tells it.

## Text sessions
- Two locks: a short one for the buffer, taken by keystrokes, and one held across a save or a merge. So typing never waits for a save, and typing during one stays pending.
- `edit(base, new)` is carried through the changes made between `base` and the buffer, so a merge landing between the UI's read and the keystroke cannot move it.
- A save checks, under the commit's lock, that the thing still has content: deleted, it fails and keeps the text. Any other failure keeps the text for the next try.
