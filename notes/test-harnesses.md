# Test harnesses
> Summary: Running and replaying seeded tests, seed runners, copied worlds, debug checks, dumps, the engine's `Peer`, measuring instructions, forged writes, planted faults, and the traps of the harnesses.

## Env vars and seeds
- Harness variables (`OSIS_*_START`, `OSIS_*_SEEDS`, ...) are read through `osis_base::testenv`. It panics on any `OSIS_*` variable not listed in core/base/testenv-known.txt (add new ones at its end) and echoes each one set: check that line, not only `1 passed`.
- `python3 tools/test_select.py --all` lists every property. A failing seed prints its own replay line: use it as printed.
- The world driver: `OSIS_WORLD_SHRINK=1` shrinks a failure (a run on every core). Replaying its printed script is often quicker: `OSIS_WORLD_START=<seed> OSIS_WORLD_SCRIPT='<script>' cargo test -p osis --test it -- --ignored --exact promises::replay_a_world_script_by_hand`. `OSIS_WORLD_DUMP=1` prints each node after each step.
- Other seeds: `OSIS_PERM_SEED` (the panic names the shard's seed), `OSIS_SYNC_SALT=<n>` (xors every sync world's seed). `OSIS_SHRINK_MATCH` and `OSIS_SHRINK_ANY` choose what counts as the same failure while shrinking.
- For a difference in what a node holds, dump the history and probe the drop decision instead of shrinking further. A shrink drops words and grants that matter.

**One test on origin/main**: commit your work, `tools/bin-at origin/main OUT -p <crate>`, and run OUT from the crate's directory. While it builds your tree is main's: edit nothing. Repeatedly: a second worktree.

## Seed runners
- Multi-seed runs go through `testenv::run_seeds`, `Seeds::run` or `run_jobs`. In a hand-rolled worker a panic skips every case after it.
- A seed per iteration is `testenv::seed_at(&[seed, round, i])`, never `seed * k + i` or `seed | 1`, which collide.
- **Hung seeds**: `OSIS_SEED_TIMEOUT_SECS` (default 600) is CPU time per run. A hung thread prints its backtrace at its next `testenv::checkpoint()`. A `ManualNet` fails as a storm past a cap of deliveries while the clock stands.
- **Coverage floors** (`testenv::reach_floor`): a property over a range checks what its seeds reached, at every size. Set the rate at about a quarter of the mean, from runs at several offsets. A case too rare for a rate is drawn on purpose, never given a floor of 0.

## Copied worlds
A setup many tests share is built once per process (`osis_base::copying::cached`, the engine's `Peer::copy`, osis's `World::copy`), and each test gets an exact in-memory copy that goes on as the original would: same next ids, rng draws, connections.
- The copy hooks are test-only (policy `test_copies`), since two live copies are one node twice.
- Commit listeners and watchers are not copied. Reopening a store is not a copy.
- A test that passes fresh and fails on a copy has found a copy unlike its original. Rerun it fresh before suspecting your edit. A product path such as a rollback may reach the same gap.

## The world harness
`core/osis/tests/it/world/` (notes/test-design.md, The world).
- **Nodes**: real `Osis` nodes over in-memory stores on one `internals::ManualNet`, with one manual clock and a skew per node. A world is a function of its seed and the calls on it. `World::new` has every contact, `strangers` none, `sharing` one shared thing; all are copied from one built per process.
- **Doing**: public calls only (`mint`, `grant`, `hand`, `share`, `remove`, `lower`, `write`, `clear`). The exception is a hostile node's commit (`forge`, `take`), since no honest node makes or serves one.
- **Faults**: `online(i, false)`, `restart`, `power_loss`, `run_failing` (the n-th durable write fails), `skew`, `hold` (a slow link), lost bytes. `quiet()` brings every node online and delivers until nothing is due.
- **`World::check`**, after a quiet, judges from the world's log alone, never from what a node says of itself: readers reached by one another read alike; nobody reads what it was never given or what was written after its removal; overwritten values are gone; standing values are read; nothing pends without a reason. A node cut off from who made a key may be told it is stranded (`World::may_strand`).
- **Named tests** build a short history, call `check` and assert their promise. Grants through things and to the public are outside the log (`mint_unlogged`). State probes (`read_secrets`, `opened_by`, `record`, `forensic`) are for a test whose promise no read shows, never for `check`.
- **Removed is never held** (`World::removed_never_held`): a node that lost a role is compared with a twin that never had it. Off in the driver until issues/removed-holds-what-never-held-lacks.md closes.
- **The driver** (`promises_hold_of_any_history_plain`) plays seeded histories on three or four nodes, forks included, and checks at each quiet. Replaying and shrinking: notes/test-harnesses.md, Env vars and seeds.
- **It cannot state**: hostile peers beyond forged commits; boxes sealed to a removed holder; in the driver, grants through things, two forks of one thing, a party switching sides, clocks drifting at a rate; a device failing inside a call (issues/sync-tests-owed.md); a purged part stripped from a stored blob, which osis-sync `deletes::` checks.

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
- What a node gives is judged at the millisecond it was sent, before whatever the sender made or applied after (`Engine::clock_last`): a grant and its removal often share one. A log served is judged by reach, replayed from the log as far as the server had heard (`reaches`); a stamp given on an entry reaches the things of its path, as a commit's path does. A log named back to a peer that named it first tells it nothing; its entries are still judged.
- Excuses are the windows of issues/removed-party-reads-until-actors-rotate.md, computed from who was linked to whom at each quiet. A new one is written there first.
- A world that acts as a party outside its node (a seed seen, a key slipped) says so: `acts_as`, `holds`.
- After a change to the ear, plant the faults issues/structural-guards.md (1) names and see them found.

## A hostile node
osis-sync's `harness/bent.rs`, played by `tests/it/bent.rs` (`one_bend_plain`, `two_bends_plain`). Eve is a real node in one of ten parts (a stranger, the admin of a trap, one removed, a store, a link's joiner, a side of a fork), with a second node of her own. She does what her node does, bent in one or two ways: a `Lie` over what she says, or a `Sign`, commits no honest node makes. One story for all, judged at each quiet by the ears and at the end by `World::stands` and what it cost.
- A new way to cheat is a `Lie` or a `Sign`, never a script: it is then tried in every part and with every other.
- One whose role ended does not hear of it (`Lie::Unhearing`), as an unmodified node would stop.
- What she forges counts in the log from when it was made, whatever time it says (`Ears::forged`).
- One case by hand: the line a failure prints.
- **Controls**: put back, it finds a role joined from two sides of a fork; a key proof counting in another side's reading; a log served on a grant's word; an end told to who claims an actor; a link left open by a second key; a Show reaching past the end it tells of, or naming an actor the shower holds the thing without; a wrong answer to a challenge taken. It does not find, as none shows in what a node opens, holds or is served here, what ordinary tests do: a grant of read passing by signature (the engine's `keys/peers.rs`), a wanted thing's roster shown to any (osis-sync's `opens.rs`), a Delete good at another store (`writer_deletes.rs`), a stamp of no writer's (`keys/peers.rs`), a basis of another thing and a key looked up by its ID alone (`keys/swapped.rs`).

## Opened again
`common::reopened` holds a node to `Engine::standing`, what it derives and owes, over an open. A difference names the index or table, the key, and both values. An index no open gives is declared `= session` in its group, with why in its doc. A new field of `Core` does not compile until `Core::standing` places it.

## Loop guards
A fixpoint loop ends in an error past a bound computed from its size, in every build (`osis_base::loop_guard::LoopGuard`), naming its last rounds. In the engine that is a fault (`Error::Endless`): a received commit that brings it is set aside, a write that does is refused, one thing's keys wait for the next input. In sync it fails a debug build at once and leaves the loop in a release (`types::restless`).

## Why kept and row dumps
Debug builds (`engine/explain.rs`):
- `Engine::why_kept(t)`, `why_role(t)`, `rows(prefix, tid)`, `describe_commit(c)`. osis-sync's `World` has each per node; `World::view(i, t)` joins them: start a sync failure there before adding prints.
- osis's `World::dump(i)`: commits held and pending with their reasons, sync status per unit, keys.
- `Engine::pends_at_quiet`: commits pending against the pending rule (notes/pending.md).
- `Engine::noted`: notifications not yet closed. Honest runs notify nothing: both worlds panic at a notification the test did not `expect`.

## The engine's Peer
`osis_engine::peer::Peer` is one node to which a test hands packages: a commit's bytes and its blobs. It imitates nothing of sync, and names what the node would fetch or wait for. Histories use it through the harness. Receive forged input on purpose and say why it is refused; never drop the result.

## Measuring
Compare old and new code by instruction counts, never by wall time.
- `tools/icount CMD...` repeats to under 0.1%, and does not say whether tests passed. Old binary: `tools/bin-at`. Threads: `OSIS_SEED_THREADS=1`. An `--exact` run counts its fixture too: compare module counts.
- `tools/cpuprof` profiles by instructions; `tools/memprof` counts allocations by owner, and `--report A B --per N` gives the growth between n and 10n.
- `tools/pertest.py` runs every default test or module alone, and compares with the last profile.
- What a binary may cost: tools/test_cost.txt (notes/gate.md, The summary).
- Why a judgement ran again: `osis_base::costs::take()` (notes/engine.md, Why a key went due).

## Forged writes
`Engine::commit_hostile(m)` commits past the writer's rules, `take_forged(id)` gives the bytes as sent, `commit_forged(m, bad)` also plants undecodable deltas. They live in engine/testing.rs and are test-only (policy `hostile_hooks`); osis reaches them through `osis::internals`. `sign_role` signs a role commit whose header says what the test likes. `Faults` (engine/faults.rs) holds what else a test plants.

## Mutation probes
`tools/mutate.py` plants faults, builds once and prints which tests fail under each. `tools/plant_sites.py` lists mechanical faults for a file. A hung test reads as a catch. Put several plants in one call. A rule read at two sites needs both planted as one, joined with `+`. A test of a change made while a peer is away passes with the in-place judgement removed, as the reconnect judges everything: plant with the peer away and back. Gaps found: issues/untested-rules.md.

## Harness footguns
**Engine**
- `Engine::local_census` keys keep their trailing `/` (`"pc/"`). A bare prefix reads no rows, so an assert of zero passes on nothing: probe each row-count assert with its mechanism off.
- `Peer::receive` wakes and re-examines after every ingest, hiding a skipped wake. Probe through `Engine::ingest`.
- `Hlc::peek` jumps to every received `ts`. A rule judging by time reads `Core::now` (notes/engine.md, The time inside a judgement).
- A test of what a store holds must keep history on the aspects it probes, or the store compacts.
- A re-entry test proves nothing unless the thing comes back through a unit that never left.
- `PageParams::set_test` shrinks wire and commit pages only, and a world built under it must not be cached.
- A change that writes nothing makes no commit.

**Worlds**
- `run` jumps to every wake within an hour of world time, so a short `until` passes inside one run: lower `horizon_ms`, or set it past the horizon. A partitioned node dials all that time and can look like a storm.
- `power_off` restarts the monotonic clock from 0; wall clocks run on.
- A run to quiet measures no waiting time. `ManualNet::drive(f)` returns the simulated time `f` took.
- `ManualNet::hold` keeps each connection in order: it reorders across connections, never within one.
- World nodes listen at `203.0.113.x`, as a dial entry lists only global addresses.

**Counting**
- `costs::take` counts per thread. Taking a count inside a `measured` closure zeroes the outer one.
- A count test that compares work per round turns `memo::check_effects` and `memo::prune_removals` off.
- A memo read before its key exists computes again at the next look: look once before counting.
- A count with a tolerance passes with a whole term dropped: make it exact where possible.

**Oracles**
- A differential counts and prints what it excludes over every world, never only over failing ones.
- A `rejects` case asserting only the error class passes on any earlier rejection.
- roles-model `family_run(stride)`: a stride sharing a factor with a dimension's size fixes that dimension.
- An issue about a failure class keeps its script, not only its seed.

## Storms and oracle fixes
- A storm: shrink it, trace the loop (`OSIS_NODE_TRACE=all`) and find the two rules undoing each other.
- An oracle or harness fix gets a small world reaching the corner and asserting the oracle's answer. The gate's seeds need not reach it.
