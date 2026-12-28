# A test reload carries session state no open has
> Summary: `Engine::reload` (doc hidden) rebuilds the indexes in place, and `load_fresh` carries about twenty in-memory fields across it only so that tests calling it keep working. The one production caller is the open, where all are empty: such a test checks an open that never happens.
> Priority: low
> Tags: engine, tests

About 34 test sites call `reload` on a live engine; a few test the carry itself (core/engine/tests/it/facade.rs). Direction: tests reopen for real (`Peer::restart`) or compare with a fresh open (`Engine::check_index`); the carry-only tests go, `reload` becomes private to the open.
