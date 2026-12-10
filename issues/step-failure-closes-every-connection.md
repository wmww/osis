# Any failed sync step closes every connection
> Summary: `Node::handle` treats every error from its step (`Node::failed`) as a store failure: every connection closes (peers and the client port's clients alike) and the modules restart, so one engine error (a bug, one bad item) drops every client and is seen only as flaky lost connections.
> Priority: normal
> Tags: sync, engine

Cause (checked in `core/sync/src/driver/mod.rs`): `handle` runs the step, the compaction trigger, the settle and the flush as one `Result`; any `Err` goes to `failed`, which ignores the error's kind (`let _ = e`), closes every connection and restarts the modules, backing off while it repeats. That is right for a store failure (spec/sync-store.md §5: the store is the truth; a frame queued in the step may tell of what the failure undid). It is not for an engine error with the store fine: the engine's transaction already rolled back whole (notes/engine.md, Atomic steps), yet a client whose call had nothing to do with it loses its connection (`OutcomeUnknown` on a write), and a bug looks like a network flake (the drop-date self-refusal was found that way).

Direction:
- Fail the step only for a store failure (`Error::Store`, an engine `Error::Store`, the engine's reload). Any other error fails the work that raised it: an input's error closes that one connection or answers that one call; a settle's act on one key reports a diagnostic and leaves that key to its next move, as the compaction trigger already does for a snapshot it cannot write (`Engine::compactions`).
- The step's queued frames must then not tell of undone work: drop only what the failed act queued (the module acts in a stretch of its own, as `Tx::step` does in the engine).
- Debug builds panic on a non-store error reaching `failed`, so tests find engine bugs instead of lost connections.
