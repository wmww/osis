# Sync test harness
> Summary: The one harness osis-sync's tests run on (`tests/it/harness`): deterministic product nodes behind the real link seam, fixtures, faults and lies, scripts and shrinking, the differential and its oracle, tracing, layers and budgets.

**Principle:** the marginal test is cheap. A test pays only for the changes it makes on a world someone already built; everything it runs is the product's sync code byte for byte.

## Architecture
- **One world, one thread.** `World` holds nodes, a link fabric (`Net`), one manual clock (per-node skew, `skew(i, ms)`) and a seeded rng. Rule tests use seed 0 (notes/testing.md, Conventions).
- **One node type.** A world node is engine, store and sync as the product runs them; a node keeping S unread is an ordinary node granted sync through the ordinary flow.
- **Hostile peers are scripts** (`lies.rs`): `lie(i, Some(Lie))` passes node i's outgoing frames through a lie and the real encoder (`Hold`, `Unanswering`, `Unreporting`, `Withhold`, `Forget`, `Full`, `RefuseRoles`); it signs only with its own keys and the node itself stays honest. No fabric knob changes content.
- **Every output is applied in one place**: `World::deliver` steps a node and hands its outputs to `osis_sync::apply` (notes/sync-driver.md, The step). No test calls `handle`.
- **Determinism.** A world is a function of its seed; sync's product code keeps no hashed collection (tools/policy.py `sync_hashed`), since one iterated into an action order reorders rng draws. Every fourth differential seed plays twice and must trace identically.
- **Time jumps to the next wake.** `run` delivers until the queue is empty, jumps to the earliest wake, and goes on until quiet (no queue, no held-back input, no wake within `horizon_ms`, an hour) or the delivery cap. `advance(ms)` is only for tests about time. A test of an `until` or keep bound puts it past the horizon, else the duty fires before the test looks; a by-time rule's test cuts the node off first, else a talking peer wakes it.
- A rule that acts at once is checked after `flush`, not `run`: with a peer unreachable, `run` passes an hour of 30 s dial ticks (about 900 deliveries). Power off every node that would dial across a long wait.
- A test of one node's duty among peers sharing it silences the others (`Lie::Withhold`), else the first sibling to act hides whether this one would.

## The seam
The sync core is sans-IO (`Node::handle(Input) -> Vec<Out>`); `trait Links { dial, send, close, wake }` carries outputs. The product's `TransportLinks` runs over osis-transport; the harness's `NodeLinks` over `Net`, a deterministic queue of real encoded frames routed by a network map (`harness/netmap.rs`: LAN segments, an uplink with public address, NAT or none; `route` picks a shared LAN address, a public address or punch, or a relay, as the product would). A relayed link ends with its relay, a punched one does not. The async driver and transports themselves are exercised only by a few loopback driver tests.

## What a world offers (core/sync/tests/it/harness)
- Nodes: `add_node`, `pair(i)` (a node of node i's account, by the product's offer), `add_bare_node`. Fixtures (`fixture`, `fixture_with`): `two_nodes`, `contacts`, `siblings`. Reads `engine(i)`, `status(i)`, `store(i)`; writes `write(i, f)`.
- Network: `partition`, `cut`, `heal`, `power_off`/`power_on` (nothing in memory survives), `net.deaf`/`net.mute` (silent peers), `net.loss` (drop and dup each reset their connection, the one way a message repeats over an ordered stream; delay reorders across connections, never within one).
- Devices: `disk_fault(i, n, DiskFault::{Fail, Unsynced, Crash})` at the n-th durable write (a crash restarts the node in place); `World::backup`/`restore`; `w.record = true` keeps every row for `forensic(i)` (by hand: hundreds of G instructions) and `disk_use(i)`.
- Caps: one `run`'s deliveries against `RULE_CAP` (2,000), `WIDE_CAP` (10,000) or `STORM_CAP` (15,000, differential and simulations), and own commits the nodes write with the clock standing against `WRITE_CAP` (`World::write_cap`), panicking with what still flows; settle rounds per step against `ROUND_CAP`, read as `costs` (notes/test-harnesses.md, Measuring).
- Quiet checks at each `run`'s end: sources are members; every must-hold body is logged and reaches each caught-up reader; no commit waits for a blob in its reach (`wanted_blobs_in_reach`). `World::parks` (differential worlds, per script step): every entry of a known commit is parked under what it awaits (`Node::lost_parks`; gaps: issues/workflow-tools-owed.md, Quiet checks).

## Scripts, shrinking, replay
- Every random layer generates a `Vec<Step>` (printed as Rust) and `play` runs it; a failure prints seed, script and replay call.
- `OSIS_SYNC_SHRINK=1` shrinks inside `harness::shrinking` (`osis_base::testenv::shrink_failure`): ddmin chunks, then `Step::simpler`, to a fixpoint or 150 candidates. A candidate counts only when it fails with the original's class (file:line and first line; `OSIS_SHRINK_MATCH=<text>`, `OSIS_SHRINK_ANY=1` loosen it), and past 3x the original's deliveries counts as passing. The shrunk script is then played on seed 0's world and says whether it fails the same way there. Run shrinks under `tools/heavy`.
- The shrunk script is a debugging aid, never the test: the reproducer is a hand-written test of only the trigger on a fixture, checked to fail with the fix undone (notes/principles.md, Never pin a seed).
- Whether a seed fails moves with any byte change (worlds and IDs come from commit bytes), so the unit of work is the shrunk script, kept in its issue. Replay it in an uncommitted scratch test as `differential::worlds("scratch", |_| vec![..])` over `OSIS_SYNC_START`/`OSIS_SYNC_SEEDS` worlds: a reproduction rate over 50-80 worlds says whether a class is still open (a heavy hold).

## The differential (`history.rs`; notes/test-properties.md, Reference-graph differential)
- Worlds: `world_of(seed, accounts, nodes)`, contacts by redeemed contact links, then pairs; built once per (seed, shape) and copied. Only `oracle_world` (the same world) hands each step's commits to the reference twins: a test calling `check`, `reference` or `lost` builds its world so, others pay nothing for the oracle. Nodes find each other only by `Engine::dial_peers`. Steps go through the engine's own flows: `Give`, `Redeem`, `Pair`, `Unpair` (on half the seeds a setup node writes nothing and is removed once), writes, faults, `Backup`/`Restore`.
- Oracle, from the history only: per account a twin of its first node (`Engine::test_copy` at setup's end) takes every handed commit; the node closure as the spec states it (`harness::node_closure`) over a `Model` of the history says what each node reads, syncs (read, unread, stub) and stores; a removed node reads and keeps nothing. Every reader reads as its twin. Excuses: `Made::know` (what each node surely received), writes lost by a release (spec/sync-set.md §3; `lost_writes`, `snapshots_lost`), mintings so lost (`unminted`). The commit of each held value is held somewhere; no node keeps an entry of a body it judges invalid.
- A failing `check` prints, per thing, the value and roster size each node and the reference read, and per node how many handed commits it lacks.
- Gaps: a thing no twin holds gives the model no grants, so a thing wrongly kept out of every closure is not caught; a fresh reader through a node keeping S unread is a simulation, not an oracle clause (issues/sync-tests-owed.md).

## Trace
`OSIS_SYNC_TRACE=<nodes>[:<only>]` (`harness/trace.rs`, over `osis_sync::trace::Trace`) prints, per delivery to a named node, each message decoded (after any lie), and the store entries and engine commits gained or lost, plus `step k: <Step>`. `<nodes>`: `all` or indices; `<only>`: tokens a line must contain (`t<k>` is thing k's tid). Lines are compact (`T`/`B`/`C` plus 6 characters, `c<n>`/`a<n>` connection ends, `w<world> d<delivery> +<ms>`) and a function of the seed. Decisions with no frame of their own are noted to `osis_base::trace` (debug builds): `verdict S.. C..: <old> -> <new> (<reason>)`, `lost access ..`, `record blobs S..: ..`, `tx rolled back at <file>:<line>`, opens' `opens: member`. `osis_base::trace::copy()` names the engine copy (`w<k>.n<i>`, twin `w<k>.r<a>`) for hand probes. `net.frames`/`Net::census` count frames per pair and kind. `World::lost_body` explains the first must-hold body a reader lacks; `World::why_role`, `members_of` explain role and read clauses (notes/test-harnesses.md). `OSIS_NO_END_CHECKS=1` replays without quiet checks.

A real node (debug builds): `OSIS_NODE_TRACE=all|<only>` on a CLI command holding its store with sync on prints the same lines on stderr, headed `d<step> +<ms>ms <took>ms`, peers by their keys' first 3 bytes; each step scans held entries, so only for debugging.

## Mutation probes
`python3 tools/mutate.py FILE OLD NEW [FILE OLD NEW ...] -- <cargo test args> [-- <filter>]` builds once with every mutant switched on `OSIS_MUTANT`, runs the built binaries per mutation, and prints a `| mutation | failing tests |` table (logs in `MUTATE_OUT`). OLD must be an expression including its receiver. Batch rows (an engine edit relinks `it` for minutes) and set `OSIS_SEED_TIMEOUT_SECS` near a seed's normal cost.

## Choices that keep the marginal test cheap
- **Fixtures built once per process, copied per test** (`osis_base::copying::cached`), through the product's flows, never planted rows. Risk: every test sees the same IDs and tie-breaks; the differential builds fresh worlds per seed. Two live copies of one fixture in one test are refused (nonce reuse).
- **Real crypto everywhere.** Rejected: a cheap fake suite: a feature builds another tree, a runtime switch is a product carve-out, and every hostile test is about signature, wrap and proof checks a lenient fake would hide.
- **Real store over the in-memory device**, with faults injected through `osis_store::Faults`.
- **Table-driven rule families** as one plain `#[test]` per row, so `tools/spec_map.py` sees each name and citation.
- **Debug checks stay on** (`check_rebuilt`, `check_index`): the incremental-against-from-scratch oracle in every test (notes/test-harnesses.md, Debug checks).

## Layers and budget
| layer | what | budget |
|---|---|---|
| spec rules | one `#[test]` per rule on a fixture copy, cited `// spec/... §N (anchor):` | 300 G; median under 0.15 G, cap 1 G |
| differential | random histories on fresh worlds per seed, heal, run to quiet, oracle above | 400 G small size |
| simulations | named scenarios with fault schedules, checked by the oracle plus the scenario's outcome | 350 G |
| scale | work counted at n and 10n from fabric and `costs` counters, never time | 100 G |
| driver | `TransportLinks` over loopback | 50 G |

Measured by `tools/icount BIN -q [<module>::]` (one process; `tools/pertest.py` sums about 1.6x higher). The default tests run near 860 G against a 450 G aim; about 60% of every module is the product's settle after each delivery, a third of it re-judging under unchanged answers (issues/derived-state-recomputed.md), so the lever is there, not in the tests. A change raising a module's count by more than 5% says why in its commit. No per-layer budget is enforced (it needs a tools/gate.sh step); the default tests fall under `default-tests` in notes/time-limits.md.
