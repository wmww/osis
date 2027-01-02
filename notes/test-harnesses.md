# Test harnesses
> Summary: Running and replaying seeded tests, seed runners, copied worlds, debug checks, dumps, measuring instructions, forged writes, planted faults, and the traps of the harnesses.

## Env vars and seeds
- Harness variables (`OSIS_*_START`, `OSIS_*_SEEDS`, ...) are read through `osis_base::testenv`. It panics on any `OSIS_*` variable not listed in core/base/testenv-known.txt (add new ones at its end) and echoes each one set: check that line, not only `1 passed`.
- `python3 tools/test_select.py --all` lists every property. A failing seed prints its own replay line: use it as printed.
- The world driver: `OSIS_WORLD_SHRINK=1` shrinks a failure (a run on every core). Replaying its printed script is often quicker: `OSIS_WORLD_START=<seed> OSIS_WORLD_SCRIPT='<script>' cargo test -p osis --test it -- --ignored --exact promises::replay_a_world_script_by_hand`. `OSIS_WORLD_DUMP=1` prints each node after each step.
- osis-perm's properties play the same worlds at every gate (`WORLDS`, `RUNS`: how many), since its rules have faults in rare worlds that wait for issues/design-pass.md: they tell only that a change broke what held. Another seed: `OSIS_SYNC_SALT=<n>` (xors every sync world's seed). `OSIS_SHRINK_MATCH` and `OSIS_SHRINK_ANY` choose what counts as the same failure while shrinking.

**One test on origin/main**: commit your work, `tools/bin-at origin/main OUT -p <crate>`, and run OUT from the crate's directory. While it builds your tree is main's: edit nothing. Repeatedly: a second worktree.

## Seed runners
- Multi-seed runs go through `testenv::run_seeds`, `Seeds::run` or `run_jobs`. In a hand-rolled worker a panic skips every case after it.
- **Hung seeds**: `OSIS_SEED_TIMEOUT_SECS` (default 600) is CPU time per run. A hung thread prints its backtrace at its next `testenv::checkpoint()`. A `ManualNet` fails as a storm past a cap of deliveries while the clock stands.

## Copied worlds
A setup many tests share is built once per process (`osis_base::copying::cached`, the engine's `Peer::copy`, osis's `World::copy`), and each test gets an exact in-memory copy that goes on as the original would: same next ids, rng draws, connections.
- The copy hooks are test-only, since two live copies are one node twice.
- A test that passes fresh and fails on a copy has found a copy unlike its original. Rerun it fresh before suspecting your edit. A product path such as a rollback may reach the same gap.

## The world harness
`core/osis/tests/it/world/` (notes/test-design.md, The world).
- **Nodes**: real `Osis` nodes over in-memory stores on one `internals::ManualNet`, with one manual clock and a skew per node. A world is a function of its seed and the calls on it. `World::new` has every contact, `strangers` none, `sharing` one shared thing; all are copied from one built per process.
- **Doing**: public calls only (`mint`, `grant`, `hand`, `share`, `remove`, `lower`, `write`, `clear`). The exception is a hostile node's commit (`forge`, `take`), since no honest node makes or serves one.
- **Faults**: `online(i, false)`, `restart`, `power_loss`, `run_failing` (the n-th durable write fails), `skew`, `hold` (a slow link), lost bytes. `quiet()` brings every node online and delivers until nothing is due.
- **`World::check`**, after a quiet, judges from the world's log alone, never from what a node says of itself: readers reached by one another read alike; nobody reads what it was never given or what was written after its revoke; overwritten values are gone; standing values are read; nothing pends without a reason. A node cut off from who made a key may be told it is stranded (`World::may_strand`).
- **Revoked is never held** (`World::revoked_never_held`): a node that lost a role is compared with a twin that never had it. Off in the driver until issues/revoked-holds-what-never-held-lacks.md closes.
- **It cannot state**: hostile peers beyond forged commits; keys sealed to a revoked actor; in the driver, actors with things behind them, two forks of one thing, a party switching sides, clocks drifting at a rate; a device failing inside a call, whose outcome only a read after the restart tells; a purged part stripped from a stored blob, which osis-sync `deletes::` checks.

## Histories
The first place for a test of what commits do at a node: notes/test-design.md, History tests. A failure names the `Way`, the aspect and each commit as `#n by B`. To reduce a failing pair, play its steps alone and take steps out.

## Skips that miss
A skip on process-wide writes (`memo::Quiet`, a `Cutoff`'s due keys) must save work alone (notes/engine.md, Quiet). Debug builds make every skip miss with `OSIS_QUIET_MISS=1`. Reads, store or commits moving under it is a bug.

## The memo's promise
`core/base/src/memo/view_sim.rs`, a default test and the property `every_answer_is_a_fresh_ones_large`: random writes, stretches undone, views, threads and failures over every kind of derived value, each answer compared with a fresh computation. Its module doc lists the ways of asking. After a change to the memo or to the sim, plant faults (`tools/mutate.py`) and see the default test find each:
- a restored container's writes not noted for the undo; a prefix first read at an older stamp; an agreed verdict not given again;
- an answer kept over a failed read, or a row kept through a failure;
- a view taking an answer, a row or a due row newer than itself, or keeping its own for all; a handed value (`put`) trusted past its view.

**It cannot state**: a container that undoes its writes without stamping them, or a field read with no stamp (the debug comparisons look for that); two writers on one container; world copies; a container dropped.

## The comparisons
Debug builds compare kept derived values with fresh runs, to find a read made without its stamp (`memo::Kind`, which says when). They are sampled by kind, a name given to a `Memo`, `Effects`, `Cutoff` or `Verdicts`: the first kept one asked for after a change, then a share of those computed. So every test binary compares each kind it can.
- **The gate fails on a kind never compared** by the tests of the crate that makes it (`tools/memo_kinds.py`, over what runs with `OSIS_MEMO_KINDS=DIR` write). It is computed, and none kept is asked for after something changed: add a test that does.
- **Where `Effects` compare nothing**: on a thread that counts costs (`costs::take`), as a comparison is one more round of its owner's; `memo::check_effects` says otherwise. A count test calls `costs::take` before the work it builds on, too.
- **By hand**: `OSIS_MEMO_CHECK=N` compares one in N kept values more, on every thread; at 1 each. Run the engine's, sync's and osis's default tests with it after adding a derived value or a container. A difference also names the run to replay: which values are compared depends on the process, so a seed shows it again for certain only at 1.

## Debug checks
Every debug-build test also checks that incremental state equals state built from scratch:
- **Rebuild check** (`apply::atomic::check_rebuilt`): a touched aspect's state equals one rebuilt from its bodies.
- **Index check** (`Engine::check_index`): an open and a rebuild equal the running node.
- **Verdict checks**: every held commit's flags are what judging gives now.
- **Row check** (`retention::leaving::rows_exact`): the history rows of changed aspects.

Whole checks run when an engine is dropped, and only where its own work covers their cost (`Engine::whole_check_due`); otherwise only what changed is checked. So a small test can miss an index row derived wrongly from records it did not touch. `Engine::check_every_tx(true)` finds the transaction that diverged. `OSIS_NO_END_CHECKS=1` skips them, by hand, so a failing world returns for inspection.

Do not sample the checks by transaction count: no small test then sees a fault that grows.

## The ears
`core/engine/tests/it/common/ear.rs` (its module doc says how it judges), in the engine's `World` and, by path, in osis-sync's hostile node. It asks no node what it holds: from the keys of a node root alone it opens what it can of every commit and blob anybody ever had. After a change to it, plant a fault and see it found.

## A hostile node
osis-sync's `harness/bent.rs`, played by `tests/it/bent.rs`: one revoked who goes on by default, `one_that_goes_on_plain`, `one_bend_plain` and `two_bends_plain` as properties. Eve is a real node in one of seven parts, with a second node of her own. She does what her node does, bent: a `Lie` over what she says, or a `Sign`, commits no honest node makes, made afresh after each honest act. A new way to cheat is a `Lie` or a `Sign`, never a script: it is then tried in every part and with every other.
- One whose role ended does not hear of it (`Lie::Unhearing`), as an unmodified node would stop.
- Her second node keeps the thing in a blind store where she was of the account, so what replaced keys sign reaches the store on a connection that shares it. At the end the store is alone with them, as a writer would bring back what it wrongly let go.
- An entry counts only in a message that moves the stream (`Lie::Pushes`): one pushed by itself is not looked at.
- What does not show in what a node opens, holds or reads is left to ordinary tests (osis-sync's `opens.rs`, `writer_deletes.rs`).

## Opened again
`common::reopened` holds a node to `Engine::standing`, what it derives and owes, over an open. An index no open gives is declared `= session` where its module declares it, with why in its doc.

## Loop guards
A fixpoint loop ends in an error past a bound computed from its size, in every build (`osis_base::loop_guard`). In the engine that is a fault (`Error::Endless`): a received commit that brings it is set aside, a write that does is refused, one thing's keys wait for the next input. In sync it fails a debug build at once and leaves the loop in a release (`types::restless`).

## Why kept and row dumps
Debug builds (`engine/explain.rs`):
- `Engine::why_kept(t)`, `why_role(t)`, `rows(prefix, tid)`, `describe_commit(c)`. osis-sync's `World` has each per node; `World::view(i, t)` joins them: start a sync failure there before adding prints.
- osis's `World::dump(i)`: commits held and pending with their reasons, sync status per unit, keys.
- `Engine::pends_at_quiet`: commits pending against the pending rule (notes/pending.md).
- `Engine::noted`: notifications not yet closed. Honest runs notify nothing: both worlds panic at a notification the test did not `expect`.

## Measuring
Compare old and new code by instruction counts, never by wall time.
- `tools/icount CMD...` repeats to under 0.1%, and does not say whether tests passed. Old binary: `tools/bin-at`. Threads: `OSIS_SEED_THREADS=1`. An `--exact` run counts its fixture too: compare module counts.
- `tools/cpuprof` profiles by instructions; `tools/memprof` counts allocations by owner, and `--report A B --per N` gives the growth between n and 10n. The engine's, sync's and osis's test binaries allocate past it: take out the `#[global_allocator]` line of their `tests/it/main.rs` for the run.
- `tools/pertest.py` runs every default test or module alone, and compares with the last profile.
- Why a judgement ran again: `osis_base::costs::take()` (notes/engine.md, Why a key went due).

## Forged writes
`Engine::commit_hostile(m)` signs `m` past the writer's role checks, after a rotation that is due, and takes it as from a peer, so its own node may hold none of it: what others are handed is `take_forged(id)`, the commit as sent. Shapes no mutation makes are built by hand (`sign` in the engine's tests). No product code asks whether a writer is hostile. They live in engine/testing.rs and are test-only; osis reaches them through `osis::internals`. `sign_role` signs a role commit whose header says what the test likes. `Faults` (engine/faults.rs) holds what else a test plants.

## Mutation probes
`tools/mutate.py` plants faults, builds once and prints which tests fail under each. `tools/plant_sites.py` lists mechanical faults for a file. A hung test reads as a catch. Put several plants in one call. A rule read at two sites needs both planted as one, joined with `+`. A test of a change made while a peer is away passes with the in-place judgement removed, as the reconnect judges everything: plant with the peer away and back. Gaps found: issues/untested-rules.md.

## Harness footguns
**Engine**
- `Engine::local_census` keys keep their trailing `/` (`"pc/"`). A bare prefix reads no rows, so an assert of zero passes on nothing: probe each row-count assert with its mechanism off.
- `Peer::receive` wakes and re-examines after every ingest, hiding a skipped wake. Probe through `Engine::ingest`.
- `Core::peek_ts` is above what is held, which may be ahead of the clock. A rule judging by time reads `Core::now` (notes/engine.md, The time inside a judgement).
- `PageParams::set_test` shrinks a commit's pages, and with `kept` those of stored states. A world built under it must not be cached.

**Worlds**
- `run` jumps to every wake within an hour of world time, so a near expiry passes inside one run: lower `horizon_ms`, or set it past the horizon. A partitioned node dials all that time and can look like a storm.
- A run to quiet measures no waiting time. `ManualNet::drive(f)` returns the simulated time `f` took.

**Counting**
- `costs::take` counts per thread. Taking a count inside a `measured` closure zeroes the outer one.
- A count test that compares work per round turns `memo::prune_removals` off.
- A count with a tolerance passes with a whole term dropped: make it exact where possible.

**Oracles**
- A storm: shrink it, trace the loop (`OSIS_NODE_TRACE=all`) and find the two rules undoing each other.
- An oracle or harness fix gets a small world reaching the corner and asserting the oracle's answer.
- A differential counts and prints what it excludes over every world, never only over failing ones.
- An issue about a failure class keeps its script, not only its seed.
