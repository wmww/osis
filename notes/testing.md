# Testing
> Summary: Where to start on tests: what runs when, what a job runs before landing, conventions, how to write a test, the models, vectors and fuzzing.

| question | where |
|---|---|
| command forms, what builds cost | notes/build.md |
| the gate: steps, selection, failures | notes/gate.md |
| replaying a seed, env vars, dumps, debug checks, measuring, traps | notes/test-harnesses.md |
| osis-sync's harness | notes/sync-test-harness.md |
| the world harness, promise tests, what planted faults showed | notes/test-design.md |
| scale checks, size budgets, memory checks | notes/test-scale.md |
| forensic and negative tests | notes/test-security.md |
| time limits | notes/time-limits.md |
| rules no test catches; where test time goes | issues/untested-rules.md; issues/test-time.md |

## When tests run
Everything runs locally; there is no CI.
- **The gate**, once per reviewed change: the default tests (every test not `#[ignore]`) and the properties at small size, of the crates the change reaches.
- **Release checks**: the same at large size on fresh seeds (Release checks, below).
- **By hand**: fuzzing, TLA+, benches, memory checks, real-network tests, anything else ignored.

**A job** runs, before landing:
- `cargo test -p <crate>` for each crate it touched, and clippy;
- the `_plain` property of each seed runner it changed or whose property the change is about;
- `cargo test -p osis --test it` when it changed engine judgement (validity, keys, rotation) or what syncs or is kept: the osis crate holds the cross-crate flows;
- `-p osis-sync` when it changed the engine's sync facade; roles-model's `_plain` properties when it changed the model; `-p osis-cli -p osis-chat` when it changed schema/.

**Sizes**: a property is an ignored test whose name ends in `_plain`, `_large` or `_exhaustive`. Its full range runs under `OSIS_FULL=1`; the gate's small size is a tenth (`osis_base::testenv::large`). `OSIS_*_START` and `_SEEDS` override both. Hand-written worlds and proptests drawing fresh seeds are default tests; a fixed seed list over a harness is a property.

**By hand**, under `tools/heavy` when it uses every core: TLA+ (Models, below); networking (notes/build.md, Profile and command forms), where any failure is a bug since nothing is seeded; world driver seeds beyond the gate's, in runs of about 40 seeds, as more pass the `heavy` limit; osis-crdt's `stream_memory_big_map`, alone.

## Release checks
They run when Tess asks, never on a coordinator's own initiative, and only while nobody else builds or tests. Draw every offset at random below 10^12. A bug only they find points at a subtle property: file it naming that property.
- `nice -n 19 env OSIS_FULL=1 PROPTEST_CASES=256 cargo test -- --include-ignored --skip sweep --skip repro_ --skip _probe --skip memory:: --skip multi_gb_value_streams`
- Check each harness's printed seed range, not only `1 passed`.

## Conventions
- **One test binary per crate**: `tests/it/main.rs` with a module per file, so a test's name is `<module>::<fn>`.
- **Ignored tests**: a property has a size word; a by-hand test says why (`#[ignore = "by hand: ..."]`); a known failure is `#[ignore = "issues/<name>.md"] repro_*`.
- **Seeds are 0.** A world or rng seed is 0, and a case the seed happened to reach is constructed (draw tids until one sorts as wanted). Distinct numbers stay only where distinctness is the point: node identities, secrets that must differ. A bug a random test finds becomes a new hand-written test holding only what triggers it (notes/principles.md, Never pin a seed). `tools/policy.py` (`pinned_seeds`) refuses nonzero seeds in sync's worlds.
- **Store draws**: the store draws from the node's rng, so how much it draws moves every later id. A test whose outcome turns on two writes at one `ts`, on id order or on which of two connections a pair keeps must construct its case. Check with `OSIS_SYNC_SALT=1..5`, or by planting extra draws in the store's commit.
- **Cadences**: the compaction trigger (notes/engine-retention.md) snapshots a small value about every third body. Counts at n and 10n compare only at the same phase.
- **Network**: default tests use in-process transports on model time and never sleep, assert on wall time or touch the network. The exceptions are two loopback tests in osis's `runtime` module. No test binds port 47380 or announces on the real LAN: a test node starts from `internals::Opening`, the `osis` binary runs with `--no-lan`.

## Test design
Why tests are shaped so: notes/principles.md, Testing. When writing one:
- It names the spec rule or property it checks, and fails with that rule's code undone. Steps go in the body.
- Oracles compare observables: reads, rosters, promised history, errors. Best-effort calls (undo availability, `commits()`, `changed()`, `Change.origin`) are never compared across nodes. An excuse comes from the generated history, never from the node under test.
- A generator does not steer around a known difference: a failure is a design question.
- A test asserting an absence first asserts the presence that makes it meaningful (the node had entered, it read before).
- An ignore takes every assertion in the test with it: split out a check of another property first.
- Before deleting a harness, every open issue whose replay uses it gets a minimal example or another replay.

**Keeping it cheap**: test rules at the engine or perm layer, or through a sync module's plain-value functions; use a full world only where crossing modules is the point. Copy a shared starting world (notes/test-harnesses.md, Copied worlds). Use a size just past the threshold the test is about (stored states page past 3 KiB), or small pages (`PageParams::set_test`). Only less work shortens the default tests: shrink, merge, move or delete a test over about 1 s.

## What finds bugs
Reading finds most: reviews, audits and simplification passes found several times more product bugs than every seed run together. Next come new targeted tests for a change and dogfooding. Rerunning old seed ranges finds almost nothing. Most bugs seeds found had no clear rule behind them, and each chase ended in a study that found one shared cause, never in more seeds. So keep a job's sizes small, study an area after its second seed fix, and spend time on reading. In osis-sync, ask what a hostile peer or a removed party controls: state it grows without bound, authority or information it states without proof, clocks and restarts.

## Models
Independent oracles in core/test/, written from spec/ and never from code; the implementation never depends on them and they are never patched to match it.
- **crdt-model**: the reference CRDT (notes/crdt.md, Reference model), oracle of osis-crdt's default tests.
- **roles-model**: the role rules along stated paths (its README; findings: notes/reference-models.md), oracle of osis-perm's `paths::` differentials. Its own searches run when it changes.
- **TLA+** (core/test/tla/): built to settle a design question, and kept only while that question is open. Each module's README gives its instances, assumptions and results, and each keeps a negative control that must fail. Run `core/test/tla/run.sh <module> [cfg...]` when a model or its spec sections change; more than one worker goes through `tools/heavy`.
- **Retired models** that notes cite by name are in git: held-model at `a3678cccca`, the TLA modules rotation, depcarry, depjoint and others at `c4f50a4a23^`, OpensVerdict and OpensLevels at `5ddcce8e71`, NetStream, NetShared, OpensRestore, OpensWants, Converge, Incarnation and Routes at `296dcb546f`.

A new TLA+ model is best written by a fresh agent given only spec/: tiny bounds, crypto as access, each property citing its spec sentence. Not modelled in TLA: clock skew, purge classes, timeouts, signals, write and admin rotation, departures inside a holder, `until` in rotation, link keys, `secrets.0` compaction.

## Conformance vectors
core/test/vectors/README.md has the format and rule IDs. Only `cbor/values.vec` and `padme/padme.vec` are files; the rest are generators run in memory, as a committed vector would only compare the implementation with its own past until the wire format is stable. A new encoding lands with a generator in `subjects/<subject>.rs`, registered in `subjects::GENERATED`. Judgement vectors (bodies, secrets, clock and order in; validity, rosters and digests out) come from osis-engine `tests/it/judgment.rs`; linked header lists and the secrets side of rotation have none yet.

## Fuzzing
core/test/fuzz/README.md. Every parser of peer or disk bytes has a target, since peer bytes must never panic. A crash becomes a regression test in its crate naming `fuzz: <target>`. Only the gate's fuzz check compiles the targets.
