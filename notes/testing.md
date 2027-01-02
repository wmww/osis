# Testing
> Summary: Where to start on tests: what runs when, what a job runs before landing, conventions, how to write a test, what finds bugs, the models, vectors and fuzzing.

| question | where |
|---|---|
| command forms, what builds cost | notes/build.md |
| the gate: steps, selection, failures, time limits | notes/gate.md |
| replaying a seed, env vars, dumps, debug checks, measuring, traps | notes/test-harnesses.md |
| osis-sync's harness | notes/sync-test-harness.md |
| kinds of test, histories, the world, promise tests | notes/test-design.md |
| scale checks, size budgets, memory checks | notes/test-scale.md |
| forensic and negative tests | notes/test-security.md |
| rules no test catches; where test time goes | issues/untested-rules.md; issues/test-time.md |

## When tests run
Everything runs locally; there is no CI.
- **The gate**, once per reviewed change: the default tests (every test not `#[ignore]`) and the properties at small size, of the crates the change reaches.
- **Release checks**: the same at large size on fresh seeds.
- **By hand**: fuzzing, TLA+, benches, memory checks, real-network tests, anything else ignored.

**A job** runs, before landing:
- `cargo test -p <crate>` for each crate it touched, and clippy;
- the `_plain` property of each seed runner it changed or whose property the change is about;
- `cargo test -p osis --test it` when it changed engine judgement (validity, keys, rotation) or what syncs or is kept: the osis crate holds the cross-crate flows;
- `-p osis-sync` when it changed the engine's sync facade; `-p osis-perm` when it changed roles-model; `-p osis-cli -p osis-chat -p osis-chat-cli` when it changed schema/.

**Sizes**: a property is an ignored test whose name ends in `_plain`, `_large` or `_exhaustive`. Its full range runs under `OSIS_FULL=1`; the gate's small size is a tenth (`osis_base::testenv::large`). `OSIS_*_START` and `_SEEDS` override both. Hand-written worlds and proptests drawing fresh seeds are default tests; a fixed seed list over a harness is a property.

**By hand**, under `tools/heavy` when it uses every core: networking, where any failure is a bug since nothing is seeded; world driver seeds in runs of about 40; osis-crdt's `stream_memory_big_map`, alone.

## Release checks
They run when Tess asks, and only while nobody else builds or tests. Draw every offset at random below 10^12. A bug only they find points at a subtle property: file it naming that property.
- `nice -n 19 env OSIS_FULL=1 PROPTEST_CASES=256 cargo test -- --include-ignored --skip sweep --skip repro_ --skip _probe --skip memory:: --skip multi_gb_value_streams`, and `cargo deny check`.
- Check each harness's printed seed range, not only `1 passed`.

## Conventions
- **One test binary per crate**: `tests/it/main.rs` with a module per file, so a test's name is `<module>::<fn>`.
- **Ignored tests**: a property has a size word; a by-hand test says why (`#[ignore = "by hand: ..."]`); a known failure is `#[ignore = "issues/<name>.md"] repro_*`.
- **Seeds are 0**, and a case the seed happened to reach is constructed. Distinct numbers stay only where distinctness is the point: node identities, secrets that must differ. `tools/policy.py` (`pinned_seeds`) refuses nonzero seeds in sync's worlds.
- **Store draws**: the store draws from the node's rng, so how much it draws moves every later ID. A test whose outcome turns on two writes at one `ts`, on ID order or on which of two connections a pair keeps must construct its case. Check with `OSIS_SYNC_SALT=1..5`.
- **Cadences**: the compaction trigger snapshots a small value about every third body. Counts at n and 10n compare only at the same phase.
- **Network**: default tests use in-process transports on model time and never sleep, assert on wall time or touch the network, but for a few over loopback (osis's `runtime`, osis-sync's `driver`, the command-line tools'). No test binds port 47380 or announces on the real LAN: a test node starts from `internals::Opening`, the `osis` binary runs with `--no-lan`.

## Test design
Why tests are shaped so: notes/principles.md, Testing. When writing one:
- It names the spec rule or property it checks, and fails with that rule's code undone.
- Oracles compare observables: reads, grants, promised history, errors. Best-effort calls (undo availability, `commits()`, `changed()`, `Change.origin`) are never compared across nodes. An excuse comes from the generated history, never from the node under test.
- A generator does not steer around a known difference: a failure is a design question.
- A test asserting an absence first asserts the presence that makes it meaningful (the node had entered, it read before).
- An ignore takes every assertion in the test with it: split out a check of another property first.
- Before deleting a harness, every open issue whose replay uses it gets a minimal example or another replay.

**Keeping it cheap**: test rules at the engine or perm layer, or through a sync module's plain-value functions; use a full world only where crossing modules is the point. Copy a shared starting world. Use a size just past the threshold the test is about (stored states page past 3 KiB), or small pages (`PageParams::set_test`). Shrink, merge, move or delete a test over about 1 s.

## What finds bugs
Reading finds most: reviews, audits and simplification passes found several times more product bugs than every seed run together. Next come new targeted tests for a change and dogfooding. Rerunning old seed ranges finds almost nothing. About half of past product faults were wrong rules the code followed, often where two rules met, and more than a third needed a revoke or lowering to happen at all: check a new rule against revoke, expiry, partial data and restarts before building it. So keep a job's sizes small, study an area after its second seed fix, and spend time on reading. In osis-sync, ask what a hostile peer or a revoked party controls: state it grows without bound, authority or information it states without proof, clocks and restarts.

For rules of who may do what: test the honest acts that come after a made-up one, not only the moment it arrives, as a rule for trust once passed a million worlds and failed on the next honest act. And let nodes learn one step at a time: a model at rest hides endless rounds.

## Models
Independent oracles in core/test/, written from spec/ and never from code; the implementation never depends on them and they are never patched to match it.
- **crdt-model**: the reference CRDT (notes/crdt.md, Reference model), oracle of osis-crdt's default tests.
- **roles-model**: the rules of who acts and what stands (its README), oracle of osis-perm's `live` differential.
- **actor-model**: the rules of issues/design-pass.md, which its spec is to be written from (its README: where each rule is, the faults found, what it lacks yet). **whose-model** is the one behind the proposal before it (notes/studies/whose-commit.md).
- **TLA+** (core/test/tla/README.md): built to settle a design question, and gone once the design is built and tests carry its controls. Best written by a fresh agent given only spec/: tiny bounds, crypto as access, each property citing its spec sentence.
- **Retired models** that notes cite by name are in git: `Unjudged` and the other TLA and key models at `f8d353d9e2`, held-model at `a3678cccca`, others found with `git log --diff-filter=D -- core/test/tla`.

## Conformance vectors
core/test/vectors/README.md has the format. Only `cbor/values.vec` and `padme/padme.vec` are files; the rest are generators run in memory until the wire format is stable. A new encoding lands with a generator in `subjects/<subject>.rs`, registered in `subjects::GENERATED`; what a decoder must refuse goes in its crate's table of refusals instead (issues/untested-rules.md).

## Fuzzing
core/test/fuzz/README.md. Every parser of peer or disk bytes has a target. A crash becomes a regression test in its crate naming `fuzz: <target>`. Only the gate's fuzz check compiles the targets.
