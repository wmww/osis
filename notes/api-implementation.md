# Rust API: implementation
> Summary: How the `osis` crate is built over the engine and sync: the one lock, how outputs leave it, closing, writes, the costs of commit listings. Files: the module docs of `core/osis/src`.

- **Reads** read the view the last hold of the lock published (notes/committed-views.md), and wait for no writer.
- **The handle** is one mutex over the `osis_sync::Node`, which owns the engine. After a call that committed, `locked` steps sync, publishes what reads read and names what watches may read otherwise; their calls and waiting futures run off the lock.
- **A client's requests** are served only by the loop that feeds the node its inputs, after its step and off the lock. So no API call runs one, and a caller holding a lock of its own never waits on one.
- **How a thing syncs** is no fact of the engine. What a watch reads of it is kept in a stamped map (`syncing::Syncs`), brought up to date at the end of each step by what it read, and published with the view, so it is read and followed as anything else. Of everything it keeps sums over what each unit counts for (`osis_sync::status::Everything`), so a step costs the units it moved.
- **With no network** the dispatcher's thread wakes the node for its ends.
- **Outputs of sync**: none without a runtime; a tokio task owning the connections; or `internals::ManualNet`, the tests' network.
- **Closing**: `close` takes the store from under every handle (`Engine::release`: the file, its lock and its open views go, and every later call fails `Closed`), then waits without a limit for the driver task, so ports are free too; not from a watch's call, which the driver may wait for. Engine calls on a multi-thread runtime run in `block_in_place`.
- **Writes** record their operations, checked as they are recorded, and build the commit under the lock at `commit`. The recorded list is also what a write at another node carries.
- **Sharing**: `set_role` takes the actor's first way and goes on until none is left. A joiner of a link is revoked, or lowered below what the link gives, in one commit with what let it in.
- **Notifications** are noted where a problem is found and written after the call's own work.

## Commit listings
One rule, `listing::listed_part`, serves history and reverts alike.
- A page costs the places walked. `in_effect` scans the commits after each one listed, so reading an aspect from its oldest costs a page times its length.
- Hearing fires costs nothing until an open's first `on_fire`, and nothing on a thing nobody hears.
