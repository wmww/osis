# A test reload carries session state no open has
> Summary: `Engine::reload` (doc hidden) rebuilds the indexes in place mid-life, and `load_fresh` carries about twenty in-memory fields across it (link keys, followed links, waits, loose records, sources, the compaction trigger, ...) only so that tests calling it keep working; the one production caller is the open, where they are all empty.
> Priority: low
> Tags: engine, tests

Cause: the in-place reload after a failed write is gone (notes/local-store.md, Failed writes: a failed write closes the node), so `load_fresh` runs in production only at `Engine::load`, on a blank `Core`. About 34 test sites still call `reload` or `rebuild_index` on a live engine to check that memory equals what an open reads, and a few test the carry itself (core/engine/tests/it/facade.rs: a link key held across a reload; a record kept loose over a reload). A test reload thus checks an open that never happens: one that keeps session state.

Direction: tests reopen for real (`Peer::restart`) or compare against a fresh open (`Engine::check_index`); delete the carry-only tests, make `reload` private to the open, and drop the carries from `load_fresh`.
