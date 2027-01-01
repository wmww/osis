# Test and gate time
> Summary: The gate should finish within 10 minutes by using less CPU, never smaller sizes. Where the CPU goes, the levers worth pulling, what was tried, how to measure.
> Priority: normal
> Tags: tests, performance, sync, engine

The gate is CPU-bound, so only less work shortens it. A full gate takes about 4,200 CPU-s (`tools/heavy --report` for today's), 60% of it default tests, 80% of those three binaries: osis-sync `it`, engine `it`, engine lib.

## Levers, by evidence
1. **osis-sync's work per delivered message** (issues/derived-state-recomputed.md). Every step settles the node, and most of it is the same whatever the message changed: read's settle a third, then taking streams in, following the engine, status. It is also most of osis's world tests.
2. **Cheaper fixtures**: fewer distinct ones, and all cached (`LocalPeer::cached`, `world_of`). A module whose time per test is near its whole time has one that is not.
3. **Work that grows past the change**: read judges every role body again as keys move, and `date_due` is a fifth of a random rotation history.
4. **Debug checks that cost what is held**: `checked_verdicts` and `check_seals` at every drop. Check what a transaction touched.
5. **Our own allocations**: `Value` trees for schema reads, fragment clones, a formatted string per derived key.
6. **Each CLI call opens the store** and judges everything held (issues/start-cost-grows-with-held.md), so a test of k calls is square in k.
7. **Fixed-seed samples among default tests** and properties whose planted faults the default tests catch: keep a hand-written test for what they alone catch, and delete them. Costliest: roles-model's two large families, the world driver, `forks::a_store_serves_every_side_of_a_fork_plain`.

Rejected: a higher `opt-level` for dependencies (a few percent); fake or remembered crypto in tests (tests and product would differ).

Slowest default test: osis-sync `rest::a_change_ends_and_leaves_a_node_at_rest`, about a minute, most of it the engine's in the step with the fork (opening seeds, `batch_ends`).

The engine compiles twice, alone and with its 700 lib tests. Moving those out saves 15 s per edit at most, and they reach about 1,500 crate-private items.

Method: notes/test-harnesses.md, Measuring.

Not checked since 5bdf109e8b.
