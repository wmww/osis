# Testing
> Summary: Index of the testing notes, plus what every test follows: principles, when each kind of test runs (gate, release checks, by hand) and what a job runs before landing, sizes, conventions every crate follows, and what nothing covers.

## Where to look
| question | where |
|---|---|
| command forms: default tests, one crate, a property, sim-sweep, old vs new | notes/build.md, Profile and command forms |
| what a job runs before landing | When tests run, below |
| the gate: steps, selection, KNOWN and NEW, policy and spec-map checks | notes/gate.md |
| replaying a seed, harness env vars, seed runners, copied worlds, debug checks | notes/test-harnesses.md |
| counting instructions, profiling, the default-test cost | notes/test-harnesses.md, Measuring |
| footguns | notes/build.md, Footguns; notes/test-harnesses.md, Harness footguns |
| held-set and rotation properties, crdt/roles/held models, TLA+, vectors, fuzz | notes/test-properties.md |
| the simulator | notes/test-sim.md |
| scale checks, budgets, benches, memory checks, performance targets | notes/test-scale.md |
| forensic, metadata and negative tests, security reviews | notes/test-security.md |
| build costs; time limits | notes/build.md, What things should cost; notes/time-limits.md |
| what a good test is, what finds bugs, open test-system work | notes/test-design.md |

## Principles
- The spec is the oracle: every MUST has a test that fails without it, and every test cites the spec section it checks (notes/gate.md, Spec-to-test map).
- Determinism: seeded randomness, injected clocks, in-process transport. A failure is a seed; a flake is a bug. The default tests never sleep, assert on wall time or touch the network.
- Peer bytes never panic: every parser is fuzzed; decoders take limits.
- Models are independent oracles: the implementation never depends on them and they are never patched to match it.
- Test design rules: notes/test-design.md and notes/principles.md.

## When tests run
Everything runs locally; there is no CI.

| when | what | how |
|---|---|---|
| the gate, once per reviewed change | the default tests (every test not `#[ignore]`), properties and sim scenarios of the crates the change reaches (properties at small size) | `tools/gate.sh` (notes/gate.md) |
| release checks | the same at large size on fresh seeds | Release checks, below |
| by hand | fuzz, TLA+, model searches beyond the gate's samples, benches, memory checks, coverage, real-network tests, `#[ignore]` tests without a size word | By hand, below |

A seed runner's sample is a property, never a default test: a test running a harness that a `_large` or `_exhaustive` property runs at more seeds (a fixed seed list, every nth case, a slice of a family) is that harness's `_plain` property, its covering set kept; so is a sampled search in a model crate. Hand-written fixed worlds stay default tests, as does a random proptest drawing fresh seeds per run.

**A job** runs, before landing (notes/agents/worker.md, Tests):
- `cargo test -p <crate>` for each crate it touched;
- the `_plain` property of each seed runner it changed or whose property its change is about (`cargo test -p <crate> <binary> -- --ignored <name>_plain`; for a quick look at `held_set_decides_plain` set `OSIS_ORDER_SEEDS=1`);
- `cargo test -p osis --test it` when it changed engine judgment (validity, keys, rotation, ending) or what syncs or is kept: the osis crate holds the cross-crate flows;
- `-p osis-sync` when it changed the engine's sync facade; `-p held-model` and its `_plain` properties when it changed crdt-model; roles-model's `_plain` properties when it changed the model; `-p osis-cli -p osis-chat` when it changed schema/;
- clippy;
- `python3 tools/policy.py` right after writing a cited test: its spec-map checks (`spec_map:` lines) catch bad citations, and its stray-anchor message quotes the whole parenthesis without naming the failing piece.

**Sizes**: a property's documented range is its large size (`OSIS_FULL=1`, release checks only); the gate's small size is a tenth (`osis_base::testenv::large`, at least one seed); explicit `OSIS_*_START`/`_SEEDS` override both. Sim scenarios: 15 seeds small, 150 large. A property over 5 minutes alone at small size gets an issue. Scale is checked by counting work, never by timing (notes/test-scale.md).

**By hand**, under `tools/heavy` when it uses every core:
- TLA+ when a model or its spec sections change: `core/test/tla/run.sh <module>` (notes/test-properties.md, Models).
- Networking, for a sync, link or transport change: notes/build.md, Profile and command forms. Real sockets, not seeded: any failure is a bug.
- osis-crdt's lib test `stream_memory_big_map` (alone, `--exact`).
- Fuzz (notes/test-properties.md, Fuzzing); roles-model searches (notes/test-properties.md, Models); sim seeds beyond the gate's (notes/test-sim.md); `cargo bench` and memory checks (notes/test-scale.md); coverage with `cargo llvm-cov --lcov --output-path lcov.info` if installed (never gated).

## Release checks
Seed-breadth runs reach what per-change sizes never do. They detect design smells, not a safety net: a bug only they find names a subtle property (notes/principles.md, Testing), fixed by a simpler rule plus a small default test.
- **When**: in the release process (not yet defined), and when Tess asks. Never on a coordinator's own initiative.
- **Alone**: only while no agent is building or testing, and no cargo-heavy agent is briefed until it ends (nice 19 does not shield the others).
- Every offset (`--from`, `_START`, `OSIS_*_SEED`) drawn at random below 10^12 (`python3 -c 'import random; print(random.randrange(10**12))'`).
- After a run: update the counts in notes/test-design.md (What finds bugs); an issue per new failure, naming the property behind it and whether the gate's selection fails it at small size (if so the selection missed it, usually a property without a size word). Check each harness's printed seed range, not only `1 passed`; judge a slow item by its CPU-s. The full set takes about 120,000 CPU-s.

Commands (the full set; an area run takes its own items), under `nice -n 19`:
- `cargo run --bin sim-sweep -- --seeds 150 --from <F> --budget-secs 3600` (every scenario). A sweep cut by its budget says so only in its per-scenario seed counts: log the seeds that ran.
- Every property not named below: `OSIS_FULL=1 PROPTEST_CASES=256 cargo test -- --include-ignored --skip sweep --skip repro_ --skip _probe --skip memory:: --skip multi_gb_value_streams` (memory checks run alone, notes/test-scale.md).
- `OSIS_FULL=1 OSIS_ORDER_START=<S> cargo test -p osis-engine --test it -- --ignored order::held_set_decides_`.
- `OSIS_CRDT_SEED=<C> cargo test -p osis-crdt -- --include-ignored --skip repro_ --skip hostile_moves --skip shrink_script`.

TLA is not a release check: it runs by hand when TLA is touched.

## Conventions
- **One test binary per crate**: `tests/it/main.rs` with a module per file, so a test's name is `<module>::<fn>`. Single-file crates (osis-base, osis-vectors, crdt-model) keep `tests/<file>.rs` (`--test cbor`, `--test vectors`, `--test props`). Nothing requires nextest, nightly or cargo-fuzz.
- **Spec citations**: `// spec/<file>.md §N[.M]: <what>` right above each `#[test]` (inside `proptest!` too); a bare `§N` refers to the last file named in that comment; a test without its own inherits the file's `//!` header citations; infrastructure tests say `// spec: none (<why>)`. An anchor `§N (name)` names the rule: each `;`-separated name (a `: gloss` after it is free) must be text of §N or a RULES anchor there. Copy a phrase from the section's body onto one comment line (a reflowed break leaves two spaces inside it); commentary goes after the parenthesis.
- **Ignored tests**: a property is named with a size word (notes/gate.md, The selection); a by-hand test says why (`#[ignore = "by hand: ..."]`); a known-failing reproducer is `#[ignore = "issues/<name>.md"] repro_*`. A crate's default tests stay under about 10 s each.
- **Seeds are 0**: a test writes the behaviour it intends; a world or rng seed is 0, and a case the seed happened to reach is constructed (draw tids until one sorts as wanted). Distinct numbers stay only where distinctness is the point: node identities, opens of one store, rotations whose secrets must differ, seals that must not share a nonce. No test replays a pinned seed or a shrunk random script: a bug a random test finds becomes a new hand-written test holding only what triggers it (notes/principles.md, Never pin a seed), an ignored `repro_*` while its issue is open, or nothing. tools/policy.py `pinned_seeds` refuses a nonzero literal seed given to sync's harness worlds and histories.
- **Store draws**: the store draws from the node's rng too, so how many it draws moves every later record id and session dot: a test whose outcome turns on two writes at one `ts`, on id order, on which of two connections a pair keeps (both dialing), or on a filter's false positive depends on draws. Construct the case, or check what the history shows (which dial stayed, the false positives counted) and compare like with like. Check by planting extra draws (`for _ in 0..k { let _ = Secret32::random(rng); }` at the top of `Pager::commit_inner`, k = 1..5) and, in osis-sync, with `OSIS_SYNC_SALT=1..k`.
- **Cadences**: the compaction trigger (notes/engine-retention-trigger.md) snapshots a small value about every third body, that body then never held as a commit: counts at n and 10n compare like with like only at the same phase of such cadences.
- **Network**: sync's tests run over the sync harness's fabric (notes/sync-test-harness.md); osis-transport's own use `osis_transport::{Net, Sched}` (in-process, model time, seeded; no tokio). Real-socket tests are by hand, except two default ones in osis's `runtime` module (`osis serve`'s listeners; two accounts over loopback QUIC). `peer://` in process runs the real P2P code over the nat.rs model. LAN announcements run over the model (`MemUdp::on_lan`, `Udp::lan`); negatives count announcements heard, never wait. `Net::punches` counts punch packets.
- **The real LAN**: no test binds port 47380 or announces on the real network (tools/policy.py enforces the shapes). A node a test builds starts from `internals::Opening` (`Lan::Off`) or uses `MemLan`; the `osis` binary under test runs with `--no-lan`; a real-socket LAN test takes an OS-picked port and loopback targets. The one exception is `announce_v6_every_interface_spec_sync_10` (by hand, through `tools/heavy`).
- **Vectors, fuzz targets, budgets**: notes/test-properties.md (Conformance vectors, Fuzzing), notes/test-scale.md.

## Not covered
The scale properties with no counter (notes/test-scale.md), the TLA+ "not covered" list (notes/test-properties.md, Models), QUIC and P2P over real sockets outside the by-hand networking check, browsers, real networks beyond localhost, GUI smoke tests of the app, and a 10^4-seed sim sweep per scenario.
