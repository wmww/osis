# Any failed sync step closes the node
> Summary: `Node::handle` treats every error from its step as a store failure: it closes the node (`Engine::close`, then `Node::shut`: every connection, the client port's included, and no further steps until the next open), so one engine error (a bug, one bad item) takes the node down until it is opened again.
> Priority: normal
> Tags: security, sync, engine

Cause (checked in `core/sync/src/driver/mod.rs`): `handle` runs the step, the compaction trigger, the settle and the flush as one `Result`; any `Err` closes the node, whatever its kind. That is right for a store failure (notes/local-store.md, Failed writes: the store closed already, and the next open reads what is durable). It is not for an engine error with the store fine: the engine's transaction already rolled back whole (notes/engine.md, Atomic steps), yet the node stops syncing and every call fails `Closed`.

A refusal a peer's data can cause reaching the step is a security bug (a hostile peer takes the node down). The redeem's join and the complete pass's upkeep now isolate refusals (`life::isolate`). Paths not yet traced to the end, each to check or isolate:
- `read/live.rs` `fresh` re-seals a body (`Engine::seal_body`), copying sections it cannot open verbatim from peer blobs: forged oversized sections could make it `TooLarge`, which fails `Read::settle`.
- `Input::Tick`'s `Engine::tick`: `tick_in` splits off only faults; stored data from a hostile writer failing to decode later (a `BadInput` class error) would fail every tick.
- `Streams::failed` and `Opens::ok` turn any error into a store `Corrupt`: an engine bug in the calls they wrap closes the node.

Direction:
- Close the node only for a store failure (`Error::Store`, an engine `Error::Store`, `Engine::closed`). Any other error fails the work that raised it: an input's error closes that one connection or answers that one call; a settle's act on one key reports a diagnostic and leaves that key to its next move, as the compaction trigger already does for a snapshot it cannot write (`Engine::compactions`).
- The step's queued frames must then not tell of undone work: drop only what the failed act queued (the module acts in a stretch of its own, as `Tx::step` does in the engine).
- Debug builds panic on a non-store error failing a step, so tests find engine bugs instead of lost connections.
