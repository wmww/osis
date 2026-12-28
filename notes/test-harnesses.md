# Test harnesses
> Summary: Running and replaying seeded tests, seed runners, copied worlds, debug checks, dumps, measuring instructions, forged writes, planted faults, and the traps of the harnesses.

## Env vars and seeds
- Harness variables (`OSIS_*_START`, `OSIS_*_SEEDS`, ...) are read through `osis_base::testenv`. It panics on any `OSIS_*` variable not listed in core/base/testenv-known.txt (add new ones at its end) and echoes each one set: check that line, not only `1 passed`.
- `python3 tools/test_select.py --all` lists every property. A failing seed prints its own replay line: use it as printed.
- The world driver: `OSIS_WORLD_SHRINK=1` shrinks a failure (a run on every core). Replaying its printed script is often quicker: `OSIS_WORLD_START=<seed> OSIS_WORLD_SCRIPT='<script>' cargo test -p osis --test it -- --ignored --exact promises::replay_a_world_script_by_hand`. `OSIS_WORLD_DUMP=1` prints each node after each step.
- Other seeds: `OSIS_PERM_SEED` (the panic names the shard's seed), `OSIS_SYNC_SALT=<n>` (xors every sync world's seed). `OSIS_SHRINK_MATCH` and `OSIS_SHRINK_ANY` choose what counts as the same failure while shrinking.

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
- **Named tests** build a short history, call `check` and assert their promise. Grants through things and to the public are outside the log (`mint_unlogged`). State probes (`read_secrets`, `opened_by`, `record`, `forensic`) are for a test whose promise no read shows, never for `check`.
- **Revoked is never held** (`World::removed_never_held`): a node that lost a role is compared with a twin that never had it. Off in the driver until issues/revoked-holds-what-never-held-lacks.md closes.
- **The driver** (`promises_hold_of_any_history_plain`) plays seeded histories on three or four nodes, forks included, and checks at each quiet. Replaying and shrinking: notes/test-harnesses.md, Env vars and seeds.
- **It cannot state**: hostile peers beyond forged commits; keys sealed to a revoked actor; in the driver, grants through things, two forks of one thing, a party switching sides, clocks drifting at a rate; a device failing inside a call (issues/sync-tests-owed.md); a purged part stripped from a stored blob, which osis-sync `deletes::` checks.

## Histories
The engine's `tests/it/history` (notes/test-design.md, History tests): the first place for a test of what commits do at a node. Add an act to `Who`, or what a write says of itself to `Step`, rather than set a world up by hand. A failure names the `Way`, the aspect and each commit as `#n by B`, n its place in the history. To reduce a failing pair, play its steps alone and take steps out.

## Skips that miss
A skip on process-wide writes (`memo::Quiet`, a `Cutoff`'s due keys) must save work alone (notes/engine.md, Quiet). Debug builds make every skip miss with `OSIS_QUIET_MISS=1`. Reads, store or commits moving under it is a bug.

## Counts beside neighbours
`osis_base::costs::beside(target, neighbours)`, by hand, runs a count test alone, then beside and after each neighbour, and panics at the first difference. `OSIS_TRACE_CALLERS=<text>` prints who began each transaction or wrote each stamp.

## Debug checks
Every debug-build test also checks that incremental state equals state built from scratch:
- **Rebuild check** (`apply::atomic::check_rebuilt`): a touched aspect's state equals one rebuilt from its bodies.
- **Index check** (`Engine::check_index`): an open and a rebuild equal the running node.
- **Verdict checks**: every held commit's flags are what judging gives now.
- **Row check** (`retention::leaving::rows_exact`): the history rows of changed aspects.

Whole checks run when an engine is dropped, and only where its own work covers their cost (`Engine::whole_check_due`); otherwise only what changed is checked. So a small test can miss an index row derived wrongly from records it did not touch. `Engine::check_every_tx(true)` finds the transaction that diverged. `OSIS_NO_END_CHECKS=1` skips them, by hand, so a failing world returns for inspection.

Do not sample the checks by transaction count: no small test then sees a fault that grows.

## The ears
`core/engine/tests/it/common/ear.rs`, in the engine's keys `World` and, by path, osis-sync's `World`. One party a node, and one that is nobody.
- Every party is taken to have every ciphertext made. So a failure "party 2 opens Part(..)" says its secrets open it, not that it was sent it. What it was sent or served by is judged apart (`Ears::served`).
- The judge is a small replay of the role commits (`Log`), by stamps. Each way to a thing is judged alone. A commit whose author is marked `hostile` is its own to give away, and what it grants counts for a party only where that party holds its grants part (`Log::granted`): a header grants nobody.
- What a node gives is judged at the millisecond it was sent, before whatever the sender made or applied after (`Engine::clock_last`): a grant and its revoke often share one. A stamp given on an entry reaches the things of its path, as a commit's path does. A permissions unit is anyone's: naming one is wrong only of what never was an actor.
- Excuses are the windows of issues/revoked-party-reads-until-actors-rotate.md, computed from who was linked to whom at each quiet. A new one is written there first.

## A hostile node
osis-sync's `harness/bent.rs`, played by `tests/it/bent.rs` (`one_bend_plain`, `two_bends_plain`). Eve is a real node in one of ten parts (a stranger, the admin of a trap, one revoked, a store, a link's joiner, a side of a fork), with a second node of her own. She does what her node does, bent in one or two ways: a `Lie` over what she says, or a `Sign`, commits no honest node makes. One story for all, judged at each quiet by the ears and at the end by `World::stands` and what it cost.
- A new way to cheat is a `Lie` or a `Sign`, never a script: it is then tried in every part and with every other.
- One whose role ended does not hear of it (`Lie::Unhearing`), as an unmodified node would stop.
- What she forges counts in the log from when it was made, whatever time it says (`Ears::forged`).
- **Controls**: put back, it finds a role joined from two sides of a fork; an end told to who claims an actor; a link left open by a second key; a Show reaching past the end it tells of, or naming an actor the shower holds the thing without. What does not show in what a node opens, holds or is served is left to ordinary tests (the engine's `keys/peers.rs`, `keys/swapped.rs`; osis-sync's `opens.rs`, `writer_deletes.rs`).

## Opened again
`common::reopened` holds a node to `Engine::standing`, what it derives and owes, over an open. A difference names the index or table, the key, and both values. An index no open gives is declared `= session` where its module declares it, with why in its doc. A new field of `Core` does not compile until `Core::standing` places it.

## Loop guards
A fixpoint loop ends in an error past a bound computed from its size, in every build (`osis_base::loop_guard::LoopGuard`), naming its last rounds. In the engine that is a fault (`Error::Endless`): a received commit that brings it is set aside, a write that does is refused, one thing's keys wait for the next input. In sync it fails a debug build at once and leaves the loop in a release (`types::restless`).

## Why kept and row dumps
Debug builds (`engine/explain.rs`):
- `Engine::why_kept(t)`, `why_role(t)`, `rows(prefix, tid)`, `describe_commit(c)`. osis-sync's `World` has each per node; `World::view(i, t)` joins them: start a sync failure there before adding prints.
- osis's `World::dump(i)`: commits held and pending with their reasons, sync status per unit, keys.
- `Engine::pends_at_quiet`: commits pending against the pending rule (notes/pending.md).
- `Engine::noted`: notifications not yet closed. Honest runs notify nothing: both worlds panic at a notification the test did not `expect`.

## Measuring
Compare old and new code by instruction counts, never by wall time.
- `tools/icount CMD...` repeats to under 0.1%, and does not say whether tests passed. Old binary: `tools/bin-at`. Threads: `OSIS_SEED_THREADS=1`. An `--exact` run counts its fixture too: compare module counts.
- `tools/cpuprof` profiles by instructions; `tools/memprof` counts allocations by owner, and `--report A B --per N` gives the growth between n and 10n.
- `tools/pertest.py` runs every default test or module alone, and compares with the last profile.
- Why a judgement ran again: `osis_base::costs::take()` (notes/engine.md, Why a key went due).

## Forged writes
`Engine::commit_hostile(m)` commits past the writer's rules, `take_forged(id)` gives the bytes as sent. They live in engine/testing.rs and are test-only; osis reaches them through `osis::internals`. `sign_role` signs a role commit whose header says what the test likes. `Faults` (engine/faults.rs) holds what else a test plants.

## Mutation probes
`tools/mutate.py` plants faults, builds once and prints which tests fail under each. `tools/plant_sites.py` lists mechanical faults for a file. A hung test reads as a catch. Put several plants in one call. A rule read at two sites needs both planted as one, joined with `+`. A test of a change made while a peer is away passes with the in-place judgement removed, as the reconnect judges everything: plant with the peer away and back. Gaps found: issues/untested-rules.md.

## Harness footguns
**Engine**
- `Engine::local_census` keys keep their trailing `/` (`"pc/"`). A bare prefix reads no rows, so an assert of zero passes on nothing: probe each row-count assert with its mechanism off.
- `Peer::receive` wakes and re-examines after every ingest, hiding a skipped wake. Probe through `Engine::ingest`.
- `Hlc::peek` jumps to every received `ts`. A rule judging by time reads `Core::now` (notes/engine.md, The time inside a judgement).
- `PageParams::set_test` shrinks wire and commit pages only, and a world built under it must not be cached.

**Worlds**
- `run` jumps to every wake within an hour of world time, so a near expiry passes inside one run: lower `horizon_ms`, or set it past the horizon. A partitioned node dials all that time and can look like a storm.
- A run to quiet measures no waiting time. `ManualNet::drive(f)` returns the simulated time `f` took.

**Counting**
- `costs::take` counts per thread. Taking a count inside a `measured` closure zeroes the outer one.
- A count test that compares work per round turns `memo::check_effects` and `memo::prune_removals` off.
- A count with a tolerance passes with a whole term dropped: make it exact where possible.

**Oracles**
- A storm: shrink it, trace the loop (`OSIS_NODE_TRACE=all`) and find the two rules undoing each other.
- An oracle or harness fix gets a small world reaching the corner and asserting the oracle's answer.
- A differential counts and prints what it excludes over every world, never only over failing ones.
- An issue about a failure class keeps its script, not only its seed.
