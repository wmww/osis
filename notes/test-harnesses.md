# Test harnesses
> Summary: How to run and replay seeded tests (env vars through `osis_base::testenv`, one test on origin/main, seed runners, coverage floors), copied worlds, skips that miss at random (`OSIS_QUIET_MISS`), the debug checks every test runs, why-kept and row dumps, loop guards, `LocalPeer` delivery by sync ID and sealed delivery, the store-contents differential, measuring (icount, cpuprof, memprof, callgrind, pertest), the default-test cost, forged writes (`commit_hostile`), mutation probes, and harness footguns.

## Env vars and seeds
- Harness env vars (`OSIS_*_START`/`_SEEDS`, `OSIS_PERM_SEED`, ...) are read through `osis_base::testenv`, which panics on an unparsable value, zero seeds, or any set `OSIS_*` variable not in core/base/testenv-known.txt (add a new one at its end; read at run time, so adding one rebuilds nothing). Probe variables: notes/build.md, Footguns.
- A set variable and an overridden range are echoed past libtest's capture: check that line on a passing run, not only `1 passed`. Per-seed output needs `-- --nocapture`. Sizes: notes/testing.md, Sizes.
- **Per-iteration seeds**: a loop drawing a seed per iteration (an order per world, a seal per round and writer) takes `osis_base::testenv::seed_at(&[seed, round, i])`, a hash of its coordinates; crdt-model's `gen::seed_at` is the same function for the models. Never `seed * k + i`: it collides once `i` reaches `k` and lands on other runs' seeds.
- **Every property and its variable**: `python3 tools/test_select.py --all`. Each harness prints its own replay line for a failing seed: use it as printed.
- **`_plain` and `_large`**: a seed runner's `_plain` runs the gate-sized sample: a fixed covering set chosen by planted faults (reading no environment), or a seed range the gate offsets; its `_large` reads the range at full size. The replay line names the `_large` where it checks a seed as the `_plain` does, else the `_plain`.
- Engine lib harnesses: `cargo test -p osis-engine --lib <path> -- --ignored --exact`; a copied binary from `tools/bin-at REV OUT --lib osis-engine` runs from `core/engine`.

Crate-wide seeds:
- **osis-crdt**: every `testutil::rng(seed)` samples other runs with `OSIS_CRDT_SEED=<n>`; a panicking test prints the effective seed. Properties take `OSIS_CRDT_START`/`_SEEDS` and draw from `testutil::fixed`, so the printed replay line is the whole replay. `OSIS_SHRINK=<seed> cargo test -p osis-crdt --lib -- --ignored shrink_script` shrinks a failing `fuzz_seq::tests::random_scripts_replay_plain_spec_5_7` script; `OSIS_CRDT_SHRINK=1` on a `crdt_equals_model` replay line shrinks its deltas (keeping to the failure's kind, as the sync harness's shrink).
- **osis-perm**: `differential`, `queries`, `incremental` sample other histories with `OSIS_PERM_SEED=<n>`; each run is 16 shards seeded `seed ^ i << 40` (the panic names the shard's seed).
- **order harness** (`held_set_decides`): `OSIS_ORDER_START`, `_SEEDS`, `_SEED` (one seed), `_LEN`, `_CLOCK`.
  - `OSIS_ORDER_SHRINK=1` shrinks each failure (`order::shrink`) and prints the history as Rust a scripted test compiles (`rust_of`). A candidate counts only when it fails as the original did (`failure_class` on its error text, which has no panic site); `OSIS_SHRINK_MATCH=<text>` keeps to failures containing the text, `OSIS_SHRINK_ANY=1` to any.
  - `OSIS_ORDER_STATS=1` prints each history and the tallies; `OSIS_ORDER_DUMP=1` explains a failing node (order.rs docs). For a node-holds-or-drops difference, a dump of the shrunk history usually names the cause; probe the drop decision rather than shrinking further.
- **seq cold edits** (engine `seq_cold_edits_keep_placement_plain`): `OSIS_SEQ_COLD_SHRINK=1` on a seed's replay line shrinks it by skipping steps (a skipped step still draws its choices, so the rest keep theirs), keeping to the failure's own check (`testenv::Failure::class`: the panic's file:line and its message's first line, numbers and lists aside, so one unwrap never shrinks to another); a placement give-up is often found faster by probing the `false` returns of `Lin::plan`/`follow`.
- **sim**: notes/test-sim.md, Running and replaying.

## One test on origin/main
Whether a test failing in a task worktree fails on main too. Both ways build in a task worktree's own target (notes/build.md: no new target dir, no `CARGO_TARGET_DIR`, never a build in /home/ai/osis).
- **Once**: in your worktree, wip-commit, then `tools/bin-at origin/main $SCRATCH/<task>-main-it -p <crate>` (`--lib <crate>` for lib tests; `$SCRATCH` a directory of your task in the scratchpad) and run `$SCRATCH/<task>-main-it <module>::<name> --exact` from the crate's directory in your worktree (`core/sync`: the binary reads its fixtures from there). It rebuilds what main changed twice (to main and back); while it builds your tree is main's: edit nothing.
- **Repeatedly, or several crates**: a second worktree with a warm target of its own, `M=$(tools/claim <task>-main)` from /home/ai/osis (at origin/main), the command form there (`cargo test -p <crate> --test it -- <module>::<name>`, run in `$M`), then `wt release` in `$M`. Never point a build at your worktree's target from another checkout, nor `git worktree add` one of your own: two checkouts on one target read each other's builds as fresh.

## Seed runners
- `osis_base::testenv`'s `run_seeds` (and `Seeds::run`, which announces an env range) runs a seed per thread per core (`OSIS_SEED_THREADS` overrides); `run_jobs` is the general runner. A multi-seed or multi-case run goes through them, not a serial loop or hand-rolled `thread::scope` workers: a panic ends such a worker, so every case it would have taken after its first failure never runs and a run reports about one failure per thread (a by-hand shred run read as cases changing path between processes).
- **Hung seeds**: `OSIS_SEED_TIMEOUT_SECS` (default 600) is CPU time, not wall, per run: a shrink's every candidate and replay counts afresh. A lower value names a hung seed early in quick runs. A hung thread prints its backtrace at its next `testenv::checkpoint()`.
- `Cpu::now()`/`secs_since` reads the CPU spent on a thread's work, including threads `par_map` and `run_jobs` ran for it. `pooled_map` is `par_map` holding a `Permit` per call, so concurrent tests and seeds share the cores.
- **Coverage floors**: a property over a seed range checks what its seeds reached with `testenv::reach_floor` at every size and offset.
  - The rate is at most what any one seed reaches and, where seeds vary, about a quarter of the mean or less; set it from runs at offsets, never from the default seeds alone.
  - A case a seed draws on purpose (a seed class: `seed % 8 < 2` large values) is asserted per seed instead.
  - A `_plain` running a fixed covering set asserts its set reaches each case exactly; its `_large` twin carries the rates (rotation `tests_property::SHAPES`).
  - A case too rare for a rate at the gate's size gets more default seeds or a draw on purpose, never a floor of 0. The order harness floors each emphasis's outcome over its own seeds, and a shape no seed reaches by construction over a run of every emphasis, with a default test pinning its path (`Seen::floors`). Its step-kind floor (a kind tried ten times commits once) counts aimed steps only: one `aim` finds nobody able to write tallies as `(unaimed)`, refused by construction; an aimed `Undo` is held to its author's roles (`check_revertible_as`), so it commits.
- **Converting a fixed-seed loop to a range**: the seed may index nothing but an RNG or a modulus. A value sized by the raw seed (terabytes at the gate's offset) aborts the whole property binary; a loop index turned seed keeps everything it fed. A thread-local setting (`PageParams::set_test`) is set inside the per-seed closure, or `Seeds::run`'s threads run at defaults and pass for the wrong reason. Run the converted property once at an offset below 10^12 before committing.

## Copied worlds
A setup many tests share is built once per test process and each test gets an exact in-memory copy of the live world: it goes on as the original would (same next commit IDs, rng draws, connections, queues, memo hits). Reopening stores is not a copy (every node restarts and syncs again).
- **Adding a cached setup**: `LocalPeer::cached(key, || (peer, extra))`, `LocalPeer::cached_world` for a world holding peers beside state that is not `Clone`, or `osis_base::copying::cached` (its module doc) for another world type. Not cached: a setup that closes and reopens a node, real-runtime tests; no osis-level harness shares a setup.
- **Hooks** (test-only, `#[doc(hidden)]`; policy.py keeps them out of product sources, since two live copies are one node twice and reuse nonces, counters and commit IDs): `Engine::test_copy(clock)`, `Store::test_copy` (memory backends only), `NodeRng::test_copy`; harness copies `Peer::copy`, `LocalPeer::copy`. Types owning identity, rng or a live store copy only through these. Event receivers are subscribed again with the unread events (`Engine::test_subscribe_with`); commit listeners are not copied. Differentials: osis-engine it `copies`.
- **A test that passes built fresh and fails on a cached setup** has found a copy that is not its original: rerun it fresh with `lp.copy()` before suspecting the edit. Each cached builder has its own key, and a thread-local filled beside the setup is stored with the cache and set again on every copy.
- **A copy's gap** may be a state a production path reaches too (a copy leaving the path wait unset matches what a rollback leaves): ask which product path reaches the same state before fixing only the copy.

## Skips that miss
A skip on process-wide writes (`memo::Quiet::holds`, a `Cutoff`'s due keys) is taken or not by what every thread wrote, so it must save work alone (notes/engine.md, Quiet). Debug builds make every such skip miss at random (`memo::skip_allowed`):
- on one thread, under `memo::missing_skips()`: the default check is `copies::a_copied_world_goes_on_as_the_original` (osis-engine it), whose third copy goes on with skips missing and must make the same commits, hold the same bytes and count the same memo and phase runs as the original;
- process-wide with `OSIS_QUIET_MISS=1` (by hand), for any test, a sync differential (its play-twice check compares two plays) or a sim sweep. A count test whose count moves under it counts work other threads decide; a test whose reads, store or commits move has found a skip that changes state, a bug.
- A store transaction that stores nothing must take no version, else the reads a miss reruns show in the stored rows (`store::a_transaction_storing_nothing_leaves_the_bytes_as_without_it`); writes inside a debug check (`costs::paused`) owe no follow, else a check scheduled by follow counts moves the counts (`memo::tests::another_threads_write_runs_a_follow_but_owes_none`).
- A debug check's schedule counts only what the node's history decides: follows this thread's writes owed (`Quiet::holds_here`; `evidence::kept::tests::another_threads_write_moves_no_comparison_schedule`), `due` calls that read a change (`effects::tests::a_due_reading_no_change_compares_nothing`); and a memo answer computed inside a check is not kept (`memo::tests::a_debug_checks_answer_spares_no_later_run`). Else a missed skip moves when a check runs, and what the check computed spares the measured code a run.

## Counts beside neighbours
For a count test whose count moves with the tests run beside it (by hand, debug builds). `osis_base::costs::beside(target, neighbours)` runs `target` on fresh threads twice alone, once while each neighbour runs on its own thread (as libtest runs them) and once after them, and panics at the first difference from the second alone: the state `target` returns (text of what its nodes hold), else the first `take` and every counter differing there (`costs::trail` records every counter of every `take`). The two alone must agree, else the target is its own neighbour. `OSIS_NEIGHBOURS=a,b` runs only the neighbours whose names hold one of the texts, to bisect. A probe names its neighbours as test fns: osis-sync `growth::declined_grants_count_alike_beside_neighbours` (the decline arm against the module's default tests, about 90 s).
- Process-wide state a node's memo layer may branch on: `memo::writes` (skips: Skips that miss) and `RECORDING` (memos computing on any thread: only a fast path's test; what a read does is decided by this thread's frames, `memo::computing`; `memo::tests::another_threads_computation_registers_no_prefix_here`).
- A difference during but not after is state touched concurrently: first rerun with no neighbours under `OSIS_QUIET_MISS=1` (Skips that miss): if the two alone differ there, a skip decides work; split the counter by caller (`costs::by_caller`) to find which follower.
- **Who began a transaction or wrote a stamp**: `OSIS_TRACE_CALLERS=all` (by hand, debug builds; or texts joined by `,`, a line printed when it holds one) prints past capture a line per store transaction begun and per counted stamp write (`osis_base::trace::caller`): the engine copy, what (`tx begun`, `stamp write <container> key <hash>`), and the repo's frames innermost first as `<crate dir>/<path>:<line> <fn>`. Each line symbolizes a backtrace, about 1 ms: on a whole sync test it prints over 100,000 lines in two minutes, so filter (`OSIS_TRACE_CALLERS=holds_here`) and run one test with `--exact`.

## Debug checks
Every debug-build test runs these, so every test is also an incremental-equals-from-scratch test. None samples. A whole check (O(everything held)) runs once at the end of the history, never per transaction; per transaction runs only what costs about what the transaction did. All are invisible to scale counts (`costs::paused`, `osis_perm::uncounted`; a memo answer computed inside one is not kept, so it spares the measured code no run).
- **Rebuild check** (`apply::atomic::check_rebuilt`): a touched aspect's state must equal `rebuilt` (spec/crdt.md §4.6), compared encoded with its derived caches. A deferred aspect (`Core::unchecked_states`) a later rebuild rewrites is never seen wrong. A test hook writing a state no body gives sets `Core::unchecked_tx`.
- **Index check** (`Engine::check_index`): on a clock stopped at the last transaction, after the node closure is walked afresh (`check_closure`), each load followed by the open's sweep (`flows::reopen_all`, as `Engine::load` runs it), compared by `Core::same_index`; a difference panics with the first differing field of `IndexDigest` (`first_diff`: a commit, thing, snapshot, or a table's key, with that key's whole entry on each side). The fresh cores borrow the node's decoded records (`Core::decoded`).
- **Verdict checks** (`Engine::checked_verdicts`, at the end of history and inside the index check): every held commit's flags are what judging it now gives (`validity::misjudged`), and every re-grant bound a role timeline memoizes is what a search finds. Per re-judge only the touched part (`misjudged_on`).
- **Row check** (`retention::leaving::rows_exact`, in the index check; notes/engine-retention-dating.md Rows): each row written in a pass is checked against the state (`leaving::check_row`); at the end the kept held writes are compared with those built from the held bodies (`bounds::index_exact`), shared per process by what they are built of (`bounds::BUILT`). `Core::unchecked_rows` records what is decided independently of the dating. Rejected: every row of each aspect per pass (n squared over a history).
- **The end of history** is the engine's drop (`impl Drop for Engine`): the verdict checks, then the index check if anything durable changed or rolled back since it last ran, else the states left unchecked. A reload runs a due index check first (`check_before_reload`). Skipped under `OSIS_NO_END_CHECKS=1`, while a panic unwinds, a load is half done (`Engine::loading`), a write's outcome is unknown, or the store fails. A copy starts checked. An engine lib test editing an index in memory sets `Engine::index_poked`. `Engine::check_every_tx(true)` (debug builds, any crate's test) runs the index check after every durable transaction and rollback, to find the one that diverged or to hold a world's every step to a fresh load where a later step of the same input would cover a gap (osis-sync `grants::a_claims_sync_secret_*`); costly, so only where that is the point.
- **Cost**: the rebuild is about 15% of the engine lib default tests (issues/index-check-rebuild-cost.md). Rejected: sampling by transaction counts (no small test then saw a fault that grows); checking per transaction only the index rows it wrote (blind to a row it should have written).
- **Planted faults** no default test catches (`tools/mutate.py`): a forgotten addendum's thing not judged again; a dropped part missing again not judged again; a rebuilt aspect not dated whole (`bounds::mark_bounded`); a replay's raise ignoring the holder's own level. Not covered: a `node/perm` row left stale when a destruction rewrites a role commit's record.

## Why kept and row dumps
Debug builds only, for a count, retention, role or read test that fails; each reads the rule's own code (docs in `engine/explain.rs`). osis-sync's `World` has each per node.
- `Engine::why_kept(t)`: rooted (with its path of strongs), or the chain of needs to the first rooted thing, or that it goes at the next pass end.
- `Engine::rows(prefix, tid)` (osis-sync `World::rows` adds the sync store's rows): each row's family, decoded key, the tids it names and bytes. `Engine::describe_rows` describes another store's rows.
- `Engine::why_role(t)`: roles, paths, secrets and `lost_due`'s clauses (`rotation::lost::explain_due`); its `kept copy` line is the retain decision (`retention::forget`). Dump the unshrunk history too: a shrink drops words and grants that matter.
- `Engine::describe_commit(c)` names a trace's `C..`. `World::sync_ids_of(t)` (any build): how each node syncs `t`.
- `World::members_of(t)`: each node's open members of `t`'s sync IDs, a line per (connection, sync ID): `n<i> <conn> n<peer> S..: Member { class, own, by, until }` (the member's `Debug`, so it follows the opens code as it changes).
- `World::view(i, t)`: node i's view of `t` in one dump: its roster, each held commit writing `t` (`describe_commit`), its `sync_ids_of` line and its open members; node tids marked `(n<j>)`, accounts `(account of n<j>)`. Start a sync failure here before adding prints across engine and osis-sync.
- Printed on failure: S1 (`growth::releasing_own_things_*`) prints the rows a fresh world's node lacks and `why_kept` of each thing they name (`growth::leaked`); the sync differential's role and read clauses (`history::closure_clauses`) print `why_role` and `members_of`.
- **Replaying without the end checks**: `OSIS_NO_END_CHECKS=1` (by hand only) also skips `World::run`'s quiet checks, so `differential::holds` and scenarios calling `check` return their world for inspection. Never set it while shrinking: a candidate whose failure is the check then passes.

## Loop guards
A fixpoint loop a bug could keep going forever panics in a debug build instead of hanging: `osis_base::loop_guard::LoopGuard` panics past a bound derived from the loop's size, naming the loop and its last 4 rounds. Guarded: `Node::settle`, `LocalPeer::wake`, `Engine::run`'s end loops. The sync `World`'s delivery cap (`World::cap`: `RULE_CAP`, `STORM_CAP`) bounds its loops and `ROUND_CAP` each step's settle rounds. `LocalPeer::sync_all` stops at n rounds; `deliver_sealed` ends when a round opens nothing.
- The bound is a closure so a release build never computes it: compute the size inside it.
- A loop deciding "something entered" from a cloned `Feed` checks the key is still present: `Feed::added` keeps keys a failed step's rollback removed, and such a loop spins to its guard.

## Delivery by sync ID over `LocalPeer`
A node takes content only of things in its node closure (spec/commits.md §4 Outside the node closure). So `LocalPeer::sync`/`sync_all` send what the sync IDs the receiver syncs carry, decided at the sender by the product's rule (`packages_under` over `Engine::carried_under`, `sync_bodies`).
- A sender's packages are built once per engine state (`SyncMemo::whole`) and trimmed per set of sync IDs (`sent_parts`). Certificate parts (`Engine::certificate_parts`) go to every node, standing for routes the harness does not play (cards, links, pairing); fires go apart (`LocalPeer::pass_fires`, to a node holding a read secret of the fire's thing).
- **Grant signals are followed as sync follows them**: a fire taken is woken through `Engine::take_carried` (the following step of `Engine::follow`: a fire held valid gives its values, `judge_fire_cuts`), so its sync ID is in the receiver's `sync_set` and the next `sync` sends under it. `sync`, `deliver` and `deliver_sealed` pass fires first, so a cli or sync failure that needs a held signal is an engine test on `sync_all` (osis-engine it `receive`, `closure`).
- No repeat work: `sync_all` stops after a round of duplicates; `sync` re-offers a package the receiver dropped only once `retention::needed::needs` moved, and repeats no delivery that came back a duplicate, nor one the receiver holds whole (`Engine::holds_whole`).
- **Hand deliveries** pick the same (each documented where defined): `common::packages_for` (`package_for` for one commit), `LocalPeer::packages_to`/`packages_to_peer` (on a copy), `common::packages_for_peer`, `common::packages_reading`, `common::give_carried`, `flows::send_carried`. In a per-seed or per-order loop use the copy-free forms.
- An observer is an account granted read and holding the thing (`common::reader`, `LocalPeer::fresh_reader`, `fresh_net`, `share`); a role-less node keeps none of a thing's content, so comparing what it reads compares nothing. A fresh reader's seed must not be a net peer's (`net(n, s)` seeds `s*1000+i`): the same seed is the same account.
- A test's receive of forged or partial input goes through `common::unless_refused`, never `let _ =`.
- `Engine::package` hand deliveries are whole: what they bring outside the closure waits for good (issues/engine-harness-whole-packages.md).

## Confidentiality over `LocalPeer`
`Package`/`deliver`/`sync` hand over plaintext commits, so a peer that lost access still reads what it is sent. "Who can read" claims use the sealed mode (`LocalPeer::sealed`, `deliver_sealed`; flows.rs `sealed_write`, `spread_sealed`). Plaintext is right for setup and for what an engine does with what arrives.

## Store-contents differential
For a refactor that must not change stored bytes or write order. Seeded `LocalPeer`/`MemoryBackend` stores are byte-deterministic once the persisted index tag is pinned (`index.rs` `VERSION` folds in `OSIS_INDEX_RULES`, a hash of the sources). Throwaway patch, on main and the branch alike: in `MemoryBackend::commit` fold each batch's ops into a running hash, and in a `Drop for Data` append `thread-name trace-hash final-hash batches rows` to a file named by an `OSIS_PROBE_*` variable; set `VERSION` to a constant; run the default tests plus the order properties on each, sort, diff. Tests that differ run to run on one build (crash, store, runtime, driver, cli, some sync and encodings tests) differ between builds too: rerun those on one build to rule them out. A store dropped on another thread moves its line to that thread's name: compare without names too.

## Measuring
Compare old and new code by instruction counts, never wall time; no timing runs inside a task. Usage is in each tool's header.
- `tools/icount CMD...` prints `INSTR <n>` (needs `kernel.perf_event_paranoid` <= 2). Counts repeat to under 0.1%; CPU-s vary 20-40%. It prints the count, not whether the tests passed: run the filter first. Old binary: `tools/bin-at`.
- After a rebase, compare against a binary built from the rebased main, never the pre-rebase baseline.
- A multi-threaded property's count moves with thread timing: compare at `OSIS_SEED_THREADS=1`.
- An `--exact` run counts its fixture too (most of a 4-node world test): compare in-process module counts (`tools/icount BIN -q <module>::`; `--exact $(tools/test_names.py BIN ^content::)` for one module alone); judge a shared-fixture change by the whole binary, which a gate pays once.
- `tools/cpuprof` (its header): use `CPUPROF_INSTR=N` (samples every N user-space instructions, so shares compare across runs; its SIGPROF mode skews with load and kills the perm `it`, crypto lib and transport binaries). It keeps 120,000 samples (then reports TRUNCATED): pick N above the run's instructions / 100,000. Over a whole binary it may write a second `OUT.<pid>`: the larger is the test binary's. It keeps every profiled object in `OUT.<pid>.objs/` (a hard link, else a copy), so samples outlive `tools/bin-at` and `pertest.py` deleting the binary; `--report` symbolizes from that copy and refuses one gone or whose build id moved. `--report` splits a cost by inlined frame and innermost line (`--inlines`), by caller (`--callers FN`) or to what FN calls (`--under FN`). Its stacks mislead for spawned threads and deep frames: confirm a suspect with `tools/icount` on an env-gated variant before changing code.
- `tools/memprof OUT CMD...` (its header): every allocation live at exit by call stack, owners reported as the innermost osis frame (a memo as its table type and method); `--report A B --per N` gives bytes per unit between a run at n and one at 10n. The test keeps what it measures live (`std::mem::forget`). Counts bytes, not time: debug builds are fine.
- What a followed key's held reads come from: `Effects::held_reads` (and `Cutoff`'s) lists each followed key's reads by container; sync `memory::held_reads_by_container_probe` (by hand, `MEM_N` commits, default 3) prints them for the engine's per-commit rows (`Engine::sync_held_reads`) and sync read (`Read::held_reads`) on both nodes, then each (follower, container)'s total.
- Exact call counts by caller (valgrind is on fastbox-0, not ostrich): `valgrind --tool=callgrind` on one test (`--test-threads=1`), `callgrind_annotate --tree=caller`; a recursive function's inclusive cost (`name'2`) counts each level again.
- Per-test wall times: `RUSTC_BOOTSTRAP=1 <binary> -Z unstable-options --report-time` from its package dir (on the binary: through cargo it builds a second artifact set).
- **What a make costs** (notes/slim-design.md, Today): osis-sync `growth::today_table` (by hand) prints, per dependent make, 1-byte change and independent minting, frames each way by kind, stored rows by family at the minting node and the second node, and kept blob bytes. At a base: `tools/bin-at BASE OUT -p osis-sync --take core/sync/tests/it/growth.rs` (the probe from this tree on the base's code), then `OUT growth::today_table --ignored --nocapture` from `core/sync`.
- **What grows per round**: osis-sync `growth::probe_counts` (by hand, `--nocapture`; `OSIS_GROWTH_ARM=own|expiry|history|held|declined|redeemed`, default every arm) prints every `costs` counter for each of ten rounds of an arm, those growing most (the last three rounds less rounds 2-4) first.
- **Every default test, or every module, alone**: `tools/pertest.py` (its header). `--modules` shows what a gate pays and where to cut; per test, which test moved. A MATCH naming packages (`osis-engine it`) builds only those; `--bin PATH` measures a built binary (a `tools/bin-at` one) without building. A compare against the last profile also catches a storm that landed passing (a test 20x its old count).

## Default-test cost
Each binary's budget is its line in tools/test_cost.txt (notes/gate.md, The summary); where the time goes and the levers left: issues/test-time.md. Only less work shortens the default tests.
- Profiles are under `/home/ai/osis-profiles/` (`pertest-<rev>`, binaries in `.bins/`): start a test-speed job from the newest with `tools/pertest.py compare` instead of profiling again.
- Measured not to help: the order harness's oracle starting from a kept copy (1.4%), every binary at once, harness inner threads at 1, opt-level 2 for workspace crates (edits build 15-20% slower), selecting default-test crates by the diff.
- Patterns that keep a new test cheap:
  - Shared setups copied per case (Copied worlds; `local_peer::Peer::fork`, `apply_order::each_order`, `order::after_setup`, osis-store `FileDevice::copy`).
  - A size bound checked at its real constant with a fixture the bound counts cheaply (a text string counts one item per byte: osis-crdt `page_items_cap_spec_8`), or reached by records instead of commits (`hostile_moves_join_bounded_spec_6`), checked at its count and one past it.
  - A rare case drawn on purpose, then histories run until a coverage tally is met (osis-crdt `snapshot_then_edit`); tally the path the test's name claims.
  - Debug checks that compare, never recompute (`Checks`, `memo::check_effects`, `engine/decoded.rs`).
  - Smaller data where the property is relative; independent pieces as separate tests or on the process's permits (`order::check`).

## Forged writes
A part no honest writer makes, to test how receivers judge it: `Engine::commit_hostile(m)` commits `m` past the writer's rules (role check, commit shape, the refusal to emit a delta it judges invalid); the writer's own copy may drop what it judges invalid, `Engine::take_forged(id)` gives the bytes as sent. `Engine::commit_forged(m, bad)` also replaces the deltas on the aspects `bad` by bytes that do not decode. Then `Engine::part_valid(id, ai)` per node. Both are `#[doc(hidden)] pub` (engine/testing.rs), so any crate's `tests/it` reaches them: engine and sync on a peer's or node's engine, osis through `osis::internals::Internals::engine` (`Mutation` as `osis::internals::engine::Mutation`). `Mutation::unchecked` stays crate-private; no test feature.

## Mutation probes
`tools/mutate.py` (usage in its doc) plants a fault, builds once, runs the given tests and prints which failed; a plant no test fails is a test gap: add a focused test, or an issue. For many plants: `MUTATE_HEAVY=1 MUTATE_PER_HOLD=2`. Reference-graph rules, where caught at all, are caught by focused tests, never by a differential or sim alone. Open gaps: Debug checks (Planted faults); issues/strip-rule-gaps.md.

## Harness footguns
**Engine and `LocalPeer`**
- `Engine::local_census` keys keep the family's trailing `/` (`"pc/"`): a lookup by the bare prefix reads no rows and an "is zero" assert passes vacuously. Probe every row-count assert with its mechanism off.
- `Engine::fires_owed` is in `FireId` order: `.last()` is the highest id, not the newest fire.
- `Hlc::peek` jumps to every received `ts`: a wait "until R's `ts`" ends the moment R arrives. A rule "as of its wall clock" reads `Hlc::wall`; a wait on wall time sets a wake.
- `local_peer::Peer::receive` wakes and re-examines after every ingest, so a wake a shortcut skips is invisible there: probe through `Engine::ingest`.
- `local_peer::Peer::pulled_anew` fills only at `receive`/`reexamine`. The order harness's `fetch_missing` never delivers what a node pulls anew: a node relying on one fails `held_set_decides` with no hint.
- `LocalPeer::sync` carries no ephemeral commit: hand one over with `memory_blob` and `ingest_memory`.
- A role commit past `grant`'s refusal needs `m.unchecked` plus `skip_writer_rules`.
- A mutation that changes nothing writes no delta, and a commit with no delta is not made (`commit_tx` returns `None`).
- `Engine::run` rolled back keeps what a trial cached in some `Core` maps: derive secrets from the store record, never from a cache filled inside a trial.
- `Meta::missing_parts` counts parts whose body is absent, not parts the node cannot open: test readability by value (`engine.get`).
- `Engine::seal_package` writes a `dw/` row at the minting node: seal after taking a census.
- A test on what a store holds keeps history on the aspects it probes: a store otherwise compacts by its own judgment.
- A thing re-entering the node closure usually rejoins by its own sync ID, so a re-entry test passes with `refetch` broken: only a dependent thing in a unit whose sync ID never left exercises it.
- A drop path that marks commits stale needs a test where the drop happens in the end-of-transaction tail: only the debug assert "stale validity left unjudged" catches a marker set after the last re-judge.
- A late-order test says which copy it delivers: a node's copy of a commit it purged is header-only.
- Hand a grant's packages to a node only after it holds the thing (a strong): what lies outside its node closure is lost.
- A kept copy syncs nothing: a test of a recorded holder leaving uses an ended way whose holder the node still syncs.
- A hand-again-until-quiet loop must not count every non-`Duplicate` result as progress (a pending commit comes back `Pending` every round): stop once a round applies nothing and leaves `Engine::pending` as it was.
- A world built under `PageParams::set_test` must not go into `LocalPeer::cached`.
- `PageParams::set_test` shrinks wire and commit pages only: a stored state pages past `PAGE_BYTES` (3 KiB, engine/pages.rs) whatever is set, so a test of a paged stored state needs a value just past it.
- `Engine::set_claim_page(n)` (`#[doc(hidden)]`, engine/write.rs) sets the claims per claim page that engine writes (spec/wire.md §5 Claim pages), so a few holders page (osis-sync it `grants::a_rotation_boxing_*`). In memory only: a power cycle puts it back to `CLAIM_PAGE`, so set it after the last `power_off` of that node.
- `Core::timer_floor = 0` does not wake a sync daemon: node-sync wakes at `next_timer` (`Node::next_wake`).

**Sync `World`**
- `run` moves the world clock by its dial ticks (about an hour on `contacts`), so an `until` a minute ahead has passed before the grantee reads; an engine's `now()` lags the world clock until that node steps; `advance` over a long wait takes minutes of dial ticks: `skew` one node's clock instead. `RULE_CAP` is per world: a hand-built world sets `w.cap = n * RULE_CAP`.
- `power_off` restarts the node's monotonic clock from 0 (`NodeClock::boot`) while wall clocks run on: a monotonic date that outlives a restart reads as far in the future.
- A storm panic in a hand world with partitions is often dial ticks toward the cut-off peers: raise `w.cap` before reading it as a loop. A world waiting out `PASS_WAIT_MS` with a node away costs 7-10 GB, mostly such ticks.
- No World lever splits a rotation from its step or one fetch over two sources: deliver such a race by hand inside the `w.write` closure, before `Input::Wrote` lets the node settle.
- `step_or_wake` keeps returning true while any node dials a partitioned peer: bound such a loop by world time. Check what a peer was served after each delivery, not after `run()`.
- The quiet checks (`unlogged_must_holds`, `unreached_must_holds`, `wanted_blobs_in_reach`) run at the end of every `World::run`, a partitioned mid-script one included: read which step's run panicked first. A test that wants a pass still under way after `run` steps by hand (`step_or_wake`).
- Streams harness: a body opened as `Opening::Taken` leaves no store entry though the pull worked: check `knows`. A late message harms only a member already at the stream, so a late-reply probe on a first join passes with its rule disabled.
- A world test of a change made while a peer is away passes with the in-place judgement removed (the first reconnect judges every member): mutation-check it with the peer away and back once first, mutating to the old behaviour, not a bare return.
- A count test built on `history::world_of` turns the memo debug comparisons off before counting (`idle::exact`).

**Counting**
- `costs::take` counts per thread: in a `LocalPeer` test it mixes every peer's work; scope the window to one peer's applies. The sync `World` splits each count by node (`name @node i`: `costs::node`, held in `World::deliver`).
- Which callers moved a count: `costs::by_caller(name, depth)` before the run records it also as `name <- f <- g` (a backtrace per record: a probe, not a suite; a tail call leaves no frame).
- `testenv::Cpu` counts only threads `testenv` ran: count other threads' work with `tools/icount`.
- A count taken inside a `measured` closure (`osis_base::costs::take`) zeroes what the closure is measured by: every n/10n check then passes at 0.
- A new `osis_base::costs` count shows in every test comparing all spans (osis `minting::`, engine `closure::`): a counter one scale test reads goes outside the shared table (as `osis_store::bytes_handed`).
- A memo's `try_settle` returns `None` for an unchanged answer: count `Some` returns against total runs. A memo read before its key is inserted computes again at the next look: look once before counting.
- An n/10n count through a real world needs an event that moves inputs alone (most also bring new keys).
- A cost test varying only what the node closure holds cannot see a pass judging every held thing when the filter is uncounted: count what is due before filtering.
- `read: judged` counts twice per judgement. An env-gated dump inside a `Cutoff` derivation also prints the debug comparison runs: read growth from `costs` counts.
- A count test with a tolerance passes with a whole term dropped: mutate each term, and make the check exact where every term can be written down.

**Models and generators**
- roles-model `family_run(stride)`: a stride sharing a factor with a dimension's size fixes that dimension; strides of mixed-radix families are coprime with every radix.
- roles-model: probe a failing world by printing it and its reference, never by shrinking it first. Two readings of one world go in one process with a thread-local switch (an env var cannot switch per call across `on_every_core` threads).
- roles-model `paths::World::lowers` counts every grant write below admin, a fresh grant of write included: it is not "a removal".
- held-model `gen::shuffle` does not reorder `Held::dots`, and `Dots::commit` takes the first range holding a dot: an order test over overlapping ranges shuffles `dots` itself.
- A generator may build states no encoder writes: before fixing a rule for one, check it decodes from bytes; a decoder test of such bytes hand-patches an encoding. `DeltaBuilder` `Add v` of a live value writes nothing.
- A loop over consecutive seeds with `rng(seed | 1)` makes seeds 2k and 2k+1 the same history.

**Oracles and isolation**
- A test meant to isolate one mechanism fails with that mechanism alone disabled: a test passing by either of two mechanisms isolates neither.
- An oracle choosing its subjects by an internal flag breaks across a refactor of that index: choose by a stable fact.
- A differential's exclusion is counted over every world it covers and printed beside the failures: applied to failing worlds only, it can excuse a large share of worlds unseen.
- A differential mapping model flags to wire shapes never emits a shape its mapping lacks: a shape rule needs a test that builds the wire input directly.
- A test whose comment claims a state asserts or tallies it. The forensic `recoverable` sees nothing of a pending copy outside the node closure: assert the value recoverable before the step that should remove it.
- A count from a process-wide counter (`memo::writes`) moves with other tests' threads: count per thread.
- Each failure kind of a property panics with its own text, so a known_failures pattern for one does not hide the other.
- A shrunk script (`OSIS_SYNC_SHRINK=1`) of a debug-check failure may shrink to another panic: compare the panic first.
- A `rejects` case asserting only the error class passes on any earlier rejection: print the error once when writing one.

**Other**
- The sync driver on a real runtime: `Knobs::driver_step` is called after each driver step, once the driver let the node go, and kept until the driver ends, so a test can pause the driver between steps and see it gone (osis it `runtime::close_returns_once_the_driver_is_gone`, on both runtimes, which waits for a value the node keeps for its life, `Knobs::text_save`, to drop).
- A redb store's clean close commits its allocator state; `std::mem::forget` of a store as a power cut fails the reopen (the file lock stays held).
- osis-perm's `paths/hand*.rs` mirror roles-model's hand worlds by name: grep `core/` before renaming a model test. A helper swapped for a "superset" one can pass the default tests and fail a `_plain` property: run the crate's `_plain` properties after a helper change.
- Ephemeral bodies do not survive a restart: a restart case of an ephemeral rule needs a durable aspect. A scale test's small size must page as its large size does.

## Un-ignoring
`tools/ignores.py --run` runs each ignored test alone: a count-based osis-sync test can pass alone and fail in the full run, so confirm an un-ignore in the crate's full run before landing.

## Long by-hand runs
Run a long by-hand job (a shrink, a sweep) from a copied test binary, as `tools/mutate.py` does, not through `cargo test`: an edit to the tree mid-run rebuilds under it and the run is lost.

## Waiting commits in World
`World::run` jumps to every wake within `HORIZON_MS` (an hour), so a commit waiting on `Drift` (`MAX_DRIFT`, also an hour) applies inside the same run: a test of a waiting commit lowers `w.horizon_ms`.

## Replays without end checks
`OSIS_NO_END_CHECKS=1` replays may end in another state than the failing check saw (a node judged lost in one, not the other); a shrink's printed state may come from an older binary. Reproducing by hand from the printed script is often faster than a full-size shrink, which waits behind gates for the heavy lock.

A before/after comparison in one worktree blocks edits until the baseline run ends (`cargo test` rebuilds on any change): take the baseline with `tools/bin-at` (One test on origin/main) and keep editing.

## Storms and oracle fixes
- A storm seed is shrunk by hand (trace the loop, print the two rules undoing each other), never by the shrinker: each candidate runs to the delivery cap, about 100 s, inside the heavy lock.
- An oracle or harness fix gets a corner test (`differential.rs`, the oracle's own corners): a small world built to reach the corner, asserting the oracle's answer there (`history::lost` by kind, `World::pass_waits`), then the checks; checked to fail with the fix undone. The gate's seeds need not reach a corner, and a shrunk script is no test (notes/principles.md, Never pin a seed). Asserting the answer keeps a drifted world loud: a script that no longer reaches its corner fails instead of passing vacuously. A fix no world can reach any more (the product took the case over) is simplified away, not tested.

Never edit files while `tools/mutate.py` is building: its plants sit in the source until it restores them, and an editor write keeps them (restore from mutate's backups).

While a gate or `tools/bin-at` holds a worktree's tree (10+ minutes), claim a spare worktree for probes. A failure class in an issue keeps its script (or shrunk form), not only its seed: seeds move and step names change.
