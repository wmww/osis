# Test and gate time
> Summary: The gate should finish within 10 minutes by using less CPU, never smaller sizes. Where the CPU goes, the levers worth pulling, what was tried, how to measure.
> Priority: normal
> Tags: tests, performance, sync, engine

The gate is CPU-bound: the machine is busy throughout, so only less work shortens it. A full gate takes about 4,200 CPU-s (`tools/heavy --report` for today's), 60% of it default tests. Three binaries are 80% of those: osis-sync `it`, engine `it`, engine lib. Budgets: tools/test_cost.txt, notes/time-limits.md.

## Levers, by evidence
1. **osis-sync's work per delivered message** (issues/derived-state-recomputed.md). Every step settles the node. The cost is flat in history and in things held, but most of it is the same whatever the message changed: read's settle a third, then taking streams in, following the engine, status. It is also most of osis's world tests and of every fixture that syncs.
2. **Cheaper fixtures**: fewer distinct ones, and all cached (`LocalPeer::cached`, `world_of`). A module whose time per test is near its whole time has one that is not.
3. **Work that grows past the change** (issues/derived-state-recomputed.md): read judges every role body again as keys move, and `date_due` is a fifth of a random rotation history.
4. **Debug checks that cost what is held**: `checked_verdicts` and `check_seals` at every drop. Check what a transaction touched.
5. A sender's package list in the engine's histories is rebuilt at each move (not measured since).
6. **Our own allocations**: `Value` trees for epochs and schema reads, fragment clones, a formatted string per derived key.
7. **Each CLI call opens the store** and judges everything held (issues/start-cost-grows-with-held.md), so a test of k calls is square in k.
8. **Fixed-seed samples among default tests** (`engine::pages` `seq_placement_differential_*`) and properties whose planted faults the default tests catch: keep a hand-written test for what they alone catch, and delete them. Costliest properties: roles-model's two large families, the world driver, `forks::a_store_serves_every_side_of_a_fork_plain`.

Ignored or run by hand here: `growth::an_actor_another_node_makes_pulls_nothing_anew` (until a make costs half).

Rejected: a higher `opt-level` for dependencies (a few percent); fake or remembered crypto in tests (tests and product would differ, and every forgery test would have to opt out).

## Builds
- The engine compiles twice, alone and with its 700 lib tests. Moving those out saves 15 s per edit at most, and they reach about 1,500 crate-private items.
- A rebase after a low crate changed rebuilds every test binary, and lints go cold.

## Method
`tools/pertest.py` per test or module, `tools/icount` for a binary, `tools/cpuprof` for a profile, `osis_base::costs::take()` for why a judgement ran again. Compare instructions, not seconds.

Not checked since 5bdf109e8b.
