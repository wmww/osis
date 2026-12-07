# Testing
> Summary: Index of the testing notes; when each kind of test runs, what a job runs before landing, sizes, release checks, conventions; what a good test is, what has found bugs, keeping tests cheap, open test-system work.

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

## Principles
- The spec is the oracle: every MUST has a test that fails without it, and every test cites the spec section it checks (notes/gate.md, Spec-to-test map).
- Determinism: seeded randomness, injected clocks, in-process transport. A failure is a seed; a flake is a bug. The default tests never sleep, assert on wall time or touch the network.
- Peer bytes never panic: every parser is fuzzed; decoders take limits.
- Models are independent oracles: the implementation never depends on them and they are never patched to match it.
- Test design rules: Test design, below, and notes/principles.md.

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
- After a run: update the counts in What finds bugs, below; an issue per new failure, naming the property behind it and whether the gate's selection fails it at small size (if so the selection missed it, usually a property without a size word). Check each harness's printed seed range, not only `1 passed`; judge a slow item by its CPU-s. The full set takes about 120,000 CPU-s.

Commands (the full set; an area run takes its own items), under `nice -n 19`:
- `cargo run --bin sim-sweep -- --seeds 150 --from <F> --budget-secs 3600` (every scenario). A sweep cut by its budget says so only in its per-scenario seed counts: log the seeds that ran.
- Every property not named below: `OSIS_FULL=1 PROPTEST_CASES=256 cargo test -- --include-ignored --skip sweep --skip repro_ --skip _probe --skip memory:: --skip multi_gb_value_streams` (memory checks run alone, notes/test-scale.md).
- `OSIS_FULL=1 OSIS_ORDER_START=<S> cargo test -p osis-engine --test it -- --ignored order::held_set_decides_`.
- `OSIS_CRDT_SEED=<C> cargo test -p osis-crdt -- --include-ignored --skip repro_ --skip hostile_moves --skip shrink_script`.

TLA is not a release check: it runs by hand when TLA is touched.

## Conventions
- **One test binary per crate**: `tests/it/main.rs` with a module per file, so a test's name is `<module>::<fn>`. Single-file crates (osis-base, osis-vectors, crdt-model) keep `tests/<file>.rs` (`--test cbor`, `--test vectors`, `--test props`). Nothing requires nextest, nightly or cargo-fuzz.
- **Spec citations**: `// spec/<file>.md §N[.M]: <what>` right above each `#[test]` (inside `proptest!` too); a bare `§N` refers to the last file named in that comment; a test without its own inherits the file's `//!` header citations; infrastructure tests say `// spec: none (<why>)`. An anchor `§N (name)` names the rule: each `;`-separated name (a `: gloss` after it is free) must be text of §N or a RULES anchor there. Copy a phrase from the section's body onto one comment line (a reflowed break leaves two spaces inside it); commentary goes after the parenthesis.
- **Ignored tests**: a property is named with a size word (notes/gate.md, The selection); a by-hand test says why (`#[ignore = "by hand: ..."]`); a known-failing reproducer is `#[ignore = "issues/<name>.md"] repro_*`. A default test stays within the `test` limit (notes/time-limits.md).
- **Seeds are 0**: a test writes the behaviour it intends; a world or rng seed is 0, and a case the seed happened to reach is constructed (draw tids until one sorts as wanted). Distinct numbers stay only where distinctness is the point: node identities, opens of one store, rotations whose secrets must differ, seals that must not share a nonce. No test replays a pinned seed or a shrunk random script: a bug a random test finds becomes a new hand-written test holding only what triggers it (notes/principles.md, Never pin a seed), an ignored `repro_*` while its issue is open, or nothing. tools/policy.py `pinned_seeds` refuses a nonzero literal seed given to sync's harness worlds and histories.
- **Store draws**: the store draws from the node's rng too, so how many it draws moves every later record id and session dot: a test whose outcome turns on two writes at one `ts`, on id order, on which of two connections a pair keeps (both dialing), or on a filter's false positive depends on draws. Construct the case, or check what the history shows (which dial stayed, the false positives counted) and compare like with like. Check by planting extra draws (`for _ in 0..k { let _ = Secret32::random(rng); }` at the top of `Pager::commit_inner`, k = 1..5) and, in osis-sync, with `OSIS_SYNC_SALT=1..k`.
- **Cadences**: the compaction trigger (notes/engine-retention.md, The compaction trigger) snapshots a small value about every third body, that body then never held as a commit: counts at n and 10n compare like with like only at the same phase of such cadences.
- **Network**: sync's tests run over the sync harness's fabric (notes/sync-test-harness.md); osis-transport's own use `osis_transport::{Net, Sched}` (in-process, model time, seeded; no tokio). Real-socket tests are by hand, except two default ones in osis's `runtime` module (`osis serve`'s listeners; two accounts over loopback QUIC). `peer://` in process runs the real P2P code over the nat.rs model. LAN announcements run over the model (`MemUdp::on_lan`, `Udp::lan`); negatives count announcements heard, never wait. `Net::punches` counts punch packets.
- **The real LAN**: no test binds port 47380 or announces on the real network (tools/policy.py enforces the shapes). A node a test builds starts from `internals::Opening` (`Lan::Off`) or uses `MemLan`; the `osis` binary under test runs with `--no-lan`; a real-socket LAN test takes an OS-picked port and loopback targets. The one exception is `announce_v6_every_interface` (by hand, through `tools/heavy`).
- **Vectors, fuzz targets, budgets**: notes/test-properties.md (Conformance vectors, Fuzzing), notes/test-scale.md.

## Test design
Each component states its few properties (crdt: the join equals the model's lawful join; engine: what a node reads is a function of the commits it holds; perm: the incremental walk equals the walk from scratch and the walk equals roles-model; rotation: no departed holder reads later content, every holder ends reading everything; sync: everything settles and must-hold bodies reach a peer that keeps them). A rule that needs a picture gets a small hand-written example. A test that names no property or rule goes.

| kind | what | size | runs |
|---|---|---|---|
| example | one spec rule or one minimal reproducer; steps in the body, no generator seed | under 1 s | every gate |
| property | one generator, one oracle, one function with a size knob | small in the gate, large in release checks | gate (selected); release |
| model | crdt-model, roles-model, held-model, TLA, with their own self-checks | small | when the model or its spec sections change |
| system | the sim: what no single engine can show (sync liveness, what peers keep, state bound) | small in the gate; large before a release | gate; release |
| timing, fuzz | release timing, libFuzzer | by hand | by hand |

Rules for every test change:
- Sizes are one function with a knob, never `_small`/`_large` twins of separate code; only the ignored sizes read `OSIS_*` ranges, and an override prints its range.
- Oracles compare observables: reads, rosters, promised history (`history()` within kept history), errors. Best-effort APIs (undo availability, `commits()`, `changed()`, `Change.origin`) are never compared across nodes. An excuse comes from the generated history, never from the node under test; exchanges between nodes run through real sync.
- A generator does not steer around a known difference; a failure is a design question.
- A differential finding becomes a hand-built test of the product rule it broke, on a fixture (notes/principles.md, Never pin a seed). A finding fixed in the oracle or the harness alone gets a corner test of the oracle's answer (notes/test-harnesses.md, Storms and oracle fixes): the gate's seeds need not reach the case, and a shrunk script is no test of it.
- A test asserting an absence (nothing reaches a node, nothing is read) first asserts the presence that makes it meaningful (the node entered, read before): absence tests passed vacuously when entry broke.
- A test comment citing the spec (a spec file, section and `;` pieces) must use text of that section for each `;` piece: policy's spec-anchor check refuses it otherwise.
- A disabled oracle answers "no model", never panics: a panic in a shared check breaks every test that plays.
- Before deleting a harness, every open issue whose replay uses it gets a minimal example (`#[ignore] repro_*` naming the issue) or a replay that survives the change.
- A change that removes or adds tests updates the note describing them and compares the touched binaries' instruction counts before and after (notes/test-harnesses.md, Default-test cost). Only less work shortens the default tests.

## What finds bugs
Over about 200 merged tasks: reading in review, audits and simplification passes found about 180 product bugs; a new targeted test or differential for the change about 45; small-size properties about 25; larger ranges, release checks and wide sweeps 15-19; dogfooding about 10; the default tests 2; TLA one (a model extended in review by the action the code met and the model lacked); re-running already-run ranges about 4 (all regressions). Of about 38 classified seed-found bugs, about 14 were slips against a clear rule and about 24 had no rule yet (the fix wrote a new spec sentence, a weaker stated property or a redesign); they clustered (arrival order × retention × validity, epochs and rotation, ephemeral), and each chase ended with a study that found one root shape, never with more seeds. Hence (notes/agents/worker.md, Tests): a job's sizes small, breadth only in release checks, never rerun old ranges, a study after the second seed fix in an area, and time spent on reviews that read, audits, dogfooding and targeted differentials.

osis-sync's module reviews (about 50 product bugs) split the same way. Reading against the spec and asking what a hostile peer or removed party controls found most, in four shapes: state a peer or time grows without bound, authority or information from unproven input, clock, restart and ordering, plain spec mismatch; seams between modules (a wrong key passed in, two logs' cursors mixed) the rest. Mutation found no product bug but about 8 tests passing with their rule removed.

- A check of one property never rides on a test ignored for another: an ignore takes every assertion in the test with it (`growth::flat_work` went unrun for days under a storage-leak ignore while work per round grew). Split the guard out first.

## Keeping tests cheap
Where the default tests' time goes and the product levers: issues/test-time.md. Test-writing levers that worked: one arm where another's rounds already include it (osis-sync growth's grant arm, the redeem arm's later rounds); a size just past the threshold the test is about (a stored state pages past `PAGE_BYTES`, 3 KiB: notes/test-harnesses.md, Harness footguns), or small test pages (`PageParams::set_test`) where wire pages are the point; n of 1 and 10 where the check is exact equality; fewer, larger elements where a size threshold is the point; a config knob for a batch size; one clock jump past a lifetime; cpuprof before guessing; a shared starting world copied per test (notes/test-harnesses.md, Copied worlds); rules tested at the engine or perm layer or through a sync module's plain-value functions, a full world only where crossing modules is the point (notes/sync-test-harness.md). A test over about 1 s (about 4 G on ostrich) is shrunk, merged, moved or deleted.

## Open work
- **Ephemeral property**, inside the ephemeral redesign, not before: one node-level property (holders sharing peers that are not lossy read alike, caps respected); the sim scenarios for liveness only; rates as a counted-work check, never timed.
- **Paged property cost**: `paged_apply_matches_whole_plain` seeds take 90-200 CPU-s each (ingest with its purge-on-replace snapshots about 30%, stored-state reloads after every step about 20%); the goal is the slowest large seed under a minute.
- Judgment vectors still missing: linked header lists (an aspect list past `CHUNK_THRESHOLD`) and the secrets-side rotation scenarios (core/test/vectors/README.md).
- held-model's comparison leaves out every aspect when a role commit carries parts outside the model (notes/test-properties.md, held-model comparison): a carve-out to close by modelling those role commits.
- Tool fixes owed: issues/workflow-tools-owed.md.

## Not covered
The scale properties with no counter (notes/test-scale.md), the TLA+ "not covered" list (notes/test-properties.md, Models), QUIC and P2P over real sockets outside the by-hand networking check, browsers, real networks beyond localhost, GUI smoke tests of the app, and a 10^4-seed sim sweep per scenario.
